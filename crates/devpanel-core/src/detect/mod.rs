use crate::models::{
    ApprovalRecord, CommandSource, CustomAction, CustomDetectorDef, Project, ServiceConfig,
    ServiceLanConfig, StackKind,
};
use crate::security::approval::service_fingerprint;
use crate::security::env_file::discover_env_files;
use crate::security::path_safety::resolve_within_root;
use chrono::Utc;
use regex::Regex;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use uuid::Uuid;

/// Result of inspecting a local folder for supported stacks, services, and actions.
#[derive(Debug, Clone)]
pub struct DetectionReport {
    pub project_name: String,
    pub root_path: PathBuf,
    pub stacks: Vec<StackKind>,
    pub services: Vec<ServiceConfig>,
    pub actions: Vec<CustomAction>,
    pub env_files: Vec<PathBuf>,
    pub warnings: Vec<String>,
}

/// Inspects a project directory and builds candidate services and actions.
///
/// SECURITY: All repository-derived commands have `approval.approved = false`
/// and `source = CommandSource::RepoDetected` (or `CustomDetector`). They cannot
/// be executed until the user explicitly reviews and approves them.
pub fn detect_project(
    root_path: &Path,
    project_id: &str,
    custom_detectors: &[CustomDetectorDef],
    global_actions: &[CustomAction],
) -> DetectionReport {
    let canonical = root_path
        .canonicalize()
        .unwrap_or_else(|_| root_path.to_owned());
    let project_name = canonical
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("project")
        .to_string();

    let mut stacks = Vec::new();
    let mut services = Vec::new();
    let mut actions = Vec::new();
    let mut warnings = Vec::new();

    detect_java_maven(
        &canonical,
        project_id,
        &mut stacks,
        &mut services,
        &mut actions,
    );
    detect_java_gradle(
        &canonical,
        project_id,
        &mut stacks,
        &mut services,
        &mut actions,
    );
    detect_node_workspace(
        &canonical,
        project_id,
        &mut stacks,
        &mut services,
        &mut actions,
    );
    detect_php(
        &canonical,
        project_id,
        &mut stacks,
        &mut services,
        &mut actions,
    );
    detect_rust(
        &canonical,
        project_id,
        &mut stacks,
        &mut services,
        &mut actions,
    );
    detect_python(
        &canonical,
        project_id,
        &mut stacks,
        &mut services,
        &mut actions,
    );
    detect_makefile(&canonical, &mut stacks, &mut actions);
    detect_docker_compose(
        &canonical,
        project_id,
        &mut stacks,
        &mut services,
        &mut actions,
        &mut warnings,
    );
    detect_static_site(&canonical, project_id, &mut stacks, &mut services);
    detect_custom_toml(
        &canonical,
        project_id,
        custom_detectors,
        &mut stacks,
        &mut services,
    );

    // Attach matching global TOML actions (copied unapproved if flagged untrusted).
    for act in global_actions {
        if act.stack_filter.is_empty() || act.stack_filter.iter().any(|s| stacks.contains(s)) {
            actions.push(act.clone());
        }
    }

    dedup_stacks(&mut stacks);
    let env_files = discover_env_files(&canonical);

    DetectionReport {
        project_name,
        root_path: canonical,
        stacks,
        services,
        actions,
        env_files,
        warnings,
    }
}

/// Converts a detection report into a `Project` record ready for review/onboarding.
pub fn build_project_from_report(report: DetectionReport, project_id: String) -> Project {
    let now = Utc::now();
    let mut services = report.services;
    for svc in &mut services {
        svc.project_id = project_id.clone();
    }
    Project {
        id: project_id,
        name: report.project_name,
        root_path: report.root_path,
        group_id: None,
        detected_stacks: report.stacks,
        services,
        custom_actions: report.actions,
        env_files: report.env_files,
        runtime: Default::default(),
        notes: None,
        created_at: now,
        updated_at: now,
    }
}

/// Quickly checks whether a directory contains known project marker files.
pub fn has_project_markers(dir: &Path) -> bool {
    const MARKERS: &[&str] = &[
        "package.json",
        "pom.xml",
        "build.gradle",
        "build.gradle.kts",
        "settings.gradle",
        "settings.gradle.kts",
        "Cargo.toml",
        "composer.json",
        "artisan",
        "pyproject.toml",
        "requirements.txt",
        "requirements-docs.txt",
        "mkdocs.yml",
        "mkdocs.yaml",
        "manage.py",
        "Makefile",
        "Caddyfile",
        "nginx.conf",
        "index.html",
        "compose.yml",
        "compose.yaml",
        "docker-compose.yml",
        "docker-compose.yaml",
        "pnpm-workspace.yaml",
        "turbo.json",
    ];
    if MARKERS.iter().any(|m| dir.join(m).is_file()) {
        return true;
    }
    // Check top-level Python scripts or 1-level nested Cargo crates (e.g. `AGI/`, `gurukhojo_mvp/`).
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.')
                || matches!(name.as_str(), "node_modules" | "target" | "dist" | "build")
            {
                continue;
            }
            if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("py") {
                return true;
            }
            if p.is_dir() && p.join("Cargo.toml").is_file() {
                return true;
            }
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn unapproved_service(
    project_id: &str,
    name: String,
    stack: StackKind,
    command: &str,
    args: Vec<String>,
    use_shell: bool,
    cwd: PathBuf,
    port: Option<u16>,
    source: CommandSource,
    note: &str,
) -> ServiceConfig {
    let mut svc = ServiceConfig {
        id: format!("svc-{}", Uuid::new_v4().simple()),
        project_id: project_id.to_string(),
        name,
        stack: Some(stack),
        command: command.to_string(),
        args,
        use_shell,
        cwd,
        port,
        url: port.map(|p| format!("http://127.0.0.1:{p}")),
        env: BTreeMap::new(),
        env_file: None,
        depends_on: Vec::new(),
        readiness_probe: None,
        restart_policy: None,
        lan_config: ServiceLanConfig::default(),
        source,
        approval: ApprovalRecord {
            approved: false,
            approved_fingerprint: None,
            approved_at: None,
            source_note: Some(note.to_string()),
        },
        auto_open_browser: false,
        color_hint: None,
    };
    // Ensure fingerprint helper works cleanly if caller inspects immediately.
    let _ = service_fingerprint(&svc);
    svc.approval.source_note = Some(note.to_string());
    svc
}

fn repo_action(
    name: &str,
    description: &str,
    command: &str,
    args: &[&str],
    stack: StackKind,
    cwd: Option<PathBuf>,
    dangerous: bool,
) -> CustomAction {
    CustomAction {
        id: format!("act-{}", Uuid::new_v4().simple()),
        name: name.to_string(),
        description: Some(description.to_string()),
        command: command.to_string(),
        args: args.iter().map(|s| (*s).to_string()).collect(),
        use_shell: false,
        cwd,
        stack_filter: vec![stack],
        env: BTreeMap::new(),
        dangerous,
        source: CommandSource::RepoDetected,
        approval: ApprovalRecord {
            approved: false,
            approved_fingerprint: None,
            approved_at: None,
            source_note: Some("Detected from repository stack preset".to_string()),
        },
    }
}

fn detect_java_maven(
    root: &Path,
    project_id: &str,
    stacks: &mut Vec<StackKind>,
    services: &mut Vec<ServiceConfig>,
    actions: &mut Vec<CustomAction>,
) {
    let pom_path = root.join("pom.xml");
    if !pom_path.is_file() {
        return;
    }
    let content = fs::read_to_string(&pom_path).unwrap_or_default();
    let has_mvnw = root.join("mvnw").is_file();
    let mvn_bin = if has_mvnw { "./mvnw" } else { "mvn" };
    let is_spring = content.contains("spring-boot");
    let modules = parse_maven_modules(&content);

    stacks.push(StackKind::JavaMaven);
    if is_spring {
        stacks.push(StackKind::SpringBoot);
    }

    if !modules.is_empty() {
        for module in modules {
            let mod_dir = root.join(&module);
            let mod_pom = mod_dir.join("pom.xml");
            if !mod_pom.is_file() {
                continue;
            }
            let mod_content = fs::read_to_string(&mod_pom).unwrap_or_default();
            let mod_spring = mod_content.contains("spring-boot")
                || mod_content.contains("spring-boot-maven-plugin");
            if mod_spring {
                stacks.push(StackKind::SpringBoot);
                let port = detect_spring_port(&mod_dir).unwrap_or(8080);
                services.push(unapproved_service(
                    project_id,
                    format!("Spring Boot ({module})"),
                    StackKind::SpringBoot,
                    mvn_bin,
                    vec!["-pl".into(), module.clone(), "spring-boot:run".into()],
                    false,
                    root.to_owned(),
                    Some(port),
                    CommandSource::RepoDetected,
                    "Detected from Maven multi-module pom.xml",
                ));
            }
        }
    } else if is_spring {
        let port = detect_spring_port(root).unwrap_or(8080);
        services.push(unapproved_service(
            project_id,
            "Spring Boot".to_string(),
            StackKind::SpringBoot,
            mvn_bin,
            vec!["spring-boot:run".into()],
            false,
            root.to_owned(),
            Some(port),
            CommandSource::RepoDetected,
            "Detected from pom.xml with spring-boot",
        ));
    } else {
        services.push(unapproved_service(
            project_id,
            "Maven Build & Run".to_string(),
            StackKind::JavaMaven,
            mvn_bin,
            vec!["compile".into(), "exec:java".into()],
            false,
            root.to_owned(),
            None,
            CommandSource::RepoDetected,
            "Detected from pom.xml",
        ));
    }

    actions.push(repo_action(
        "Maven Test",
        "Run unit and integration tests with Maven",
        mvn_bin,
        &["test"],
        StackKind::JavaMaven,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Maven Clean Compile",
        "Clean build output and compile all sources",
        mvn_bin,
        &["clean", "compile"],
        StackKind::JavaMaven,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Maven Package (skip tests)",
        "Package JAR artifact without running tests",
        mvn_bin,
        &["package", "-DskipTests"],
        StackKind::JavaMaven,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Maven Verify",
        "Run verification lifecycle checks and integration tests",
        mvn_bin,
        &["verify"],
        StackKind::JavaMaven,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Dependency Tree",
        "Print resolved Maven dependency tree",
        mvn_bin,
        &["dependency:tree"],
        StackKind::JavaMaven,
        Some(root.to_owned()),
        false,
    ));
}

fn parse_maven_modules(xml: &str) -> Vec<String> {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)<module>\s*([^<]+?)\s*</module>").expect("valid regex"));
    RE.captures_iter(xml)
        .filter_map(|c| c.get(1).map(|m| m.as_str().trim().to_string()))
        .filter(|m| !m.is_empty() && !m.contains("..") && !m.starts_with('/'))
        .collect()
}

fn detect_spring_port(dir: &Path) -> Option<u16> {
    crate::stack_workbench::parse_spring_config(dir).server_port
}

fn detect_java_gradle(
    root: &Path,
    project_id: &str,
    stacks: &mut Vec<StackKind>,
    services: &mut Vec<ServiceConfig>,
    actions: &mut Vec<CustomAction>,
) {
    let build = root.join("build.gradle");
    let build_kts = root.join("build.gradle.kts");
    let settings = root.join("settings.gradle");
    let settings_kts = root.join("settings.gradle.kts");
    if !build.is_file() && !build_kts.is_file() && !settings.is_file() && !settings_kts.is_file() {
        return;
    }

    let gradlew = root.join("gradlew").is_file();
    let gradle_bin = if gradlew { "./gradlew" } else { "gradle" };
    let build_text = fs::read_to_string(&build)
        .or_else(|_| fs::read_to_string(&build_kts))
        .unwrap_or_default();
    let settings_text = fs::read_to_string(&settings)
        .or_else(|_| fs::read_to_string(&settings_kts))
        .unwrap_or_default();

    stacks.push(StackKind::JavaGradle);
    let is_spring = build_text.contains("org.springframework.boot");
    if is_spring {
        stacks.push(StackKind::SpringBoot);
    }

    let subprojects = parse_gradle_includes(&settings_text);
    if !subprojects.is_empty() {
        let mut found_sub = false;
        for sub in subprojects {
            let rel = sub.replace(':', "/");
            let sub_dir = root.join(&rel);
            let sub_build = fs::read_to_string(sub_dir.join("build.gradle"))
                .or_else(|_| fs::read_to_string(sub_dir.join("build.gradle.kts")))
                .unwrap_or_default();
            if sub_build.contains("org.springframework.boot") {
                found_sub = true;
                stacks.push(StackKind::SpringBoot);
                let port = detect_spring_port(&sub_dir).unwrap_or(8080);
                services.push(unapproved_service(
                    project_id,
                    format!("Spring Boot ({sub})"),
                    StackKind::SpringBoot,
                    gradle_bin,
                    vec![format!(":{sub}:bootRun")],
                    false,
                    root.to_owned(),
                    Some(port),
                    CommandSource::RepoDetected,
                    "Detected from Gradle multi-module settings",
                ));
            }
        }
        if !found_sub {
            services.push(unapproved_service(
                project_id,
                "Gradle Run".to_string(),
                StackKind::JavaGradle,
                gradle_bin,
                vec!["run".into()],
                false,
                root.to_owned(),
                None,
                CommandSource::RepoDetected,
                "Detected from Gradle project",
            ));
        }
    } else if is_spring {
        let port = detect_spring_port(root).unwrap_or(8080);
        services.push(unapproved_service(
            project_id,
            "Spring Boot (Gradle)".to_string(),
            StackKind::SpringBoot,
            gradle_bin,
            vec!["bootRun".into()],
            false,
            root.to_owned(),
            Some(port),
            CommandSource::RepoDetected,
            "Detected from build.gradle with Spring Boot plugin",
        ));
    } else {
        services.push(unapproved_service(
            project_id,
            "Gradle Run".to_string(),
            StackKind::JavaGradle,
            gradle_bin,
            vec!["run".into()],
            false,
            root.to_owned(),
            None,
            CommandSource::RepoDetected,
            "Detected from build.gradle",
        ));
    }

    actions.push(repo_action(
        "Gradle Test",
        "Run tests with Gradle",
        gradle_bin,
        &["test"],
        StackKind::JavaGradle,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Gradle Build",
        "Compile, test, and assemble project artifacts",
        gradle_bin,
        &["build"],
        StackKind::JavaGradle,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Gradle Check",
        "Run Gradle verification tasks (tests & checks)",
        gradle_bin,
        &["check"],
        StackKind::JavaGradle,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Gradle Dependencies",
        "Display Gradle dependency graph",
        gradle_bin,
        &["dependencies"],
        StackKind::JavaGradle,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Gradle Clean Build",
        "Clean build cache and run a full Gradle build",
        gradle_bin,
        &["clean", "build"],
        StackKind::JavaGradle,
        Some(root.to_owned()),
        false,
    ));
}

fn parse_gradle_includes(settings_text: &str) -> Vec<String> {
    crate::stack_workbench::parse_gradle_includes(settings_text)
}

fn detect_node_package_manager(root: &Path) -> (StackKind, &'static str) {
    // Priority 1: concrete lockfiles (prevents misclassifying npm repos that also contain
    // `pnpm-workspace.yaml` alongside `package-lock.json`, e.g. `dhirajnavghare.com` & `sanatan.cc`).
    if root.join("bun.lockb").is_file() || root.join("bun.lock").is_file() {
        return (StackKind::NodeBun, "bun");
    }
    if root.join("pnpm-lock.yaml").is_file() {
        return (StackKind::NodePnpm, "pnpm");
    }
    if root.join("yarn.lock").is_file() {
        return (StackKind::NodeYarn, "yarn");
    }
    if root.join("package-lock.json").is_file() || root.join("npm-shrinkwrap.json").is_file() {
        return (StackKind::NodeNpm, "npm");
    }
    // Priority 2: Corepack `packageManager` field in `package.json`.
    if let Ok(raw) = fs::read_to_string(root.join("package.json"))
        && let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw)
        && let Some(pm) = json.get("packageManager").and_then(|v| v.as_str())
    {
        if pm.starts_with("pnpm@") {
            return (StackKind::NodePnpm, "pnpm");
        }
        if pm.starts_with("yarn@") {
            return (StackKind::NodeYarn, "yarn");
        }
        if pm.starts_with("bun@") {
            return (StackKind::NodeBun, "bun");
        }
        if pm.starts_with("npm@") {
            return (StackKind::NodeNpm, "npm");
        }
    }
    // Priority 3: workspace marker fallback when no lockfile or `packageManager` exists.
    if root.join("pnpm-workspace.yaml").is_file() {
        (StackKind::NodePnpm, "pnpm")
    } else {
        (StackKind::NodeNpm, "npm")
    }
}

fn detect_node_workspace(
    root: &Path,
    project_id: &str,
    stacks: &mut Vec<StackKind>,
    services: &mut Vec<ServiceConfig>,
    actions: &mut Vec<CustomAction>,
) {
    let pkg_path = root.join("package.json");
    if !pkg_path.is_file() {
        return;
    }

    let (pm_stack, pm_bin) = detect_node_package_manager(root);
    stacks.push(pm_stack.clone());

    let pkg_dirs = collect_node_packages(root);
    for dir in pkg_dirs {
        let p_path = dir.join("package.json");
        let Ok(raw) = fs::read_to_string(&p_path) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) else {
            continue;
        };
        let pkg_name = json
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| {
                dir.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("app")
                    .to_string()
            });

        let deps_contains = |needle: &str| {
            ["dependencies", "devDependencies"].iter().any(|section| {
                json.get(*section)
                    .and_then(|d| d.as_object())
                    .is_some_and(|m| m.contains_key(needle))
            })
        };

        let is_expo = crate::expo::inspect_expo_project(&dir).is_some_and(|i| i.is_expo);
        let is_react_native = !is_expo && deps_contains("react-native");
        let is_next = deps_contains("next");
        let is_vite = deps_contains("vite")
            || dir.join("vite.config.ts").is_file()
            || dir.join("vite.config.js").is_file()
            || dir.join("vite.config.mjs").is_file();
        let is_cra = !is_next && !is_vite && deps_contains("react-scripts");
        let is_fastify = !is_next && !is_vite && deps_contains("fastify");

        let svc_stack = if is_expo {
            stacks.push(StackKind::Expo);
            StackKind::Expo
        } else if is_react_native {
            stacks.push(StackKind::ReactNative);
            StackKind::ReactNative
        } else if is_next {
            stacks.push(StackKind::NextJs);
            StackKind::NextJs
        } else if is_vite {
            stacks.push(StackKind::Vite);
            StackKind::Vite
        } else if is_cra {
            stacks.push(StackKind::CreateReactApp);
            StackKind::CreateReactApp
        } else if is_fastify {
            stacks.push(StackKind::Fastify);
            StackKind::Fastify
        } else {
            pm_stack.clone()
        };

        if let Some(scripts) = json.get("scripts").and_then(|s| s.as_object()) {
            let run_script = if scripts.contains_key("dev") {
                Some("dev")
            } else if scripts.contains_key("start") {
                Some("start")
            } else {
                None
            };

            if let Some(script_name) = run_script {
                let script_body = scripts
                    .get(script_name)
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let default_port =
                    extract_port_from_script(script_body).or(if is_expo || is_react_native {
                        Some(8081)
                    } else if is_next || is_cra || is_fastify {
                        Some(3000)
                    } else if is_vite {
                        crate::stack_workbench::detect_vite_config_port(&dir).or(Some(5173))
                    } else {
                        None
                    });
                let args = match pm_bin {
                    "npm" | "bun" => vec!["run".into(), script_name.into()],
                    _ => vec![script_name.into()],
                };
                services.push(unapproved_service(
                    project_id,
                    format!("{pkg_name} ({script_name})"),
                    svc_stack.clone(),
                    pm_bin,
                    args,
                    false,
                    dir.clone(),
                    default_port,
                    CommandSource::RepoDetected,
                    &format!("Detected from package.json script '{script_name}'"),
                ));
            } else if dir == root && dir.join("index.js").is_file() {
                services.push(unapproved_service(
                    project_id,
                    format!("{pkg_name} (index.js)"),
                    svc_stack.clone(),
                    "node",
                    vec!["index.js".into()],
                    false,
                    dir.clone(),
                    None,
                    CommandSource::RepoDetected,
                    "Detected Node.js entry point index.js",
                ));
            }

            if scripts.contains_key("build") && dir == root {
                let args = match pm_bin {
                    "npm" | "bun" => ["run", "build"],
                    _ => ["build", ""],
                };
                let slice: Vec<&str> = args.into_iter().filter(|s| !s.is_empty()).collect();
                actions.push(repo_action(
                    "Build",
                    "Run package.json build script",
                    pm_bin,
                    &slice,
                    pm_stack.clone(),
                    Some(dir.clone()),
                    false,
                ));
            }
            if scripts.contains_key("test") && dir == root {
                let args = match pm_bin {
                    "npm" | "bun" => ["run", "test"],
                    _ => ["test", ""],
                };
                let slice: Vec<&str> = args.into_iter().filter(|s| !s.is_empty()).collect();
                actions.push(repo_action(
                    "Test",
                    "Run package.json test script",
                    pm_bin,
                    &slice,
                    pm_stack.clone(),
                    Some(dir.clone()),
                    false,
                ));
            }
            if scripts.contains_key("lint") && dir == root {
                let args = match pm_bin {
                    "npm" | "bun" => ["run", "lint"],
                    _ => ["lint", ""],
                };
                let slice: Vec<&str> = args.into_iter().filter(|s| !s.is_empty()).collect();
                actions.push(repo_action(
                    "Lint",
                    "Run package.json lint script",
                    pm_bin,
                    &slice,
                    pm_stack.clone(),
                    Some(dir.clone()),
                    false,
                ));
            }
            if dir == root && !is_expo && !is_react_native {
                let mut added_names = Vec::new();
                let mut push_web_script =
                    |acts: &mut Vec<CustomAction>, script: &str, title: &str, desc: &str| {
                        if scripts.contains_key(script) && !added_names.contains(&title.to_string())
                        {
                            let args: Vec<&str> = match pm_bin {
                                "npm" | "bun" => vec!["run", script],
                                _ => vec![script],
                            };
                            acts.push(repo_action(
                                title,
                                desc,
                                pm_bin,
                                &args,
                                svc_stack.clone(),
                                Some(dir.clone()),
                                false,
                            ));
                            added_names.push(title.to_string());
                        }
                    };
                for (script, title, desc) in [
                    ("typecheck", "Typecheck", "Run TypeScript type check"),
                    ("type-check", "Typecheck", "Run TypeScript type check"),
                    (
                        "preview",
                        "Preview Build",
                        "Preview production build locally",
                    ),
                    ("format", "Format", "Format source files"),
                    ("fmt", "Format", "Format source files"),
                    ("format:check", "Format Check", "Check code formatting"),
                    ("lint:strict", "Strict Lint", "Run strict linter check"),
                    ("test:e2e", "E2E Tests", "Run end-to-end tests"),
                    ("e2e", "E2E Tests", "Run end-to-end tests"),
                    ("test:unit", "Unit Tests", "Run unit tests"),
                    (
                        "test:integration",
                        "Integration Tests",
                        "Run integration tests",
                    ),
                    ("test:coverage", "Test Coverage", "Run tests with coverage"),
                    ("test:ci", "CI Tests", "Run CI test suite"),
                    ("test:a11y", "A11y Tests", "Run accessibility tests"),
                    ("verify", "Verify", "Run project verification pipeline"),
                    ("validate", "Validate", "Run full validation suite"),
                    ("check:config", "Check Config", "Validate app configuration"),
                    ("check:budget", "Bundle Budget", "Check bundle size budget"),
                    ("dev:watch", "Dev Watch", "Run server in watch mode"),
                    (
                        "generate:schema",
                        "Generate Schema",
                        "Generate database schema definitions",
                    ),
                    ("examples", "Run Examples", "Run project example scripts"),
                    ("benchmark", "Benchmark", "Run project benchmarks"),
                    ("db:generate", "DB Generate", "Generate database client"),
                    ("prisma:generate", "DB Generate", "Generate Prisma client"),
                    ("db:migrate", "DB Migrate", "Run database migrations"),
                    ("prisma:migrate", "DB Migrate", "Run Prisma migrations"),
                    ("migrate", "DB Migrate", "Run Knex database migrations"),
                    (
                        "migrate:rollback",
                        "DB Rollback",
                        "Rollback latest database migration",
                    ),
                    ("db:seed", "DB Seed", "Seed database with initial data"),
                    ("seed", "DB Seed", "Seed database with initial data"),
                    ("db:push", "DB Push", "Push database schema changes"),
                    ("prisma:push", "DB Push", "Push Prisma schema changes"),
                    ("db:studio", "DB Studio", "Launch database studio UI"),
                    ("prisma:studio", "DB Studio", "Launch Prisma Studio UI"),
                    (
                        "build:standalone",
                        "Standalone Build",
                        "Build standalone production output",
                    ),
                ] {
                    push_web_script(actions, script, title, desc);
                }
                if (deps_contains("typescript") || dir.join("tsconfig.json").is_file())
                    && !added_names.contains(&"Typecheck".to_string())
                {
                    actions.push(repo_action(
                        "Typecheck",
                        "Run TypeScript compiler check without emitting files",
                        "npx",
                        &["tsc", "--noEmit"],
                        svc_stack.clone(),
                        Some(dir.clone()),
                        false,
                    ));
                }
                if (deps_contains("prisma") || dir.join("prisma/schema.prisma").is_file())
                    && dir.join("prisma/schema.prisma").is_file()
                {
                    actions.push(repo_action(
                        "Prisma Validate",
                        "Validate Prisma schema syntax and relations",
                        "npx",
                        &["prisma", "validate"],
                        svc_stack.clone(),
                        Some(dir.clone()),
                        false,
                    ));
                }
                if is_next {
                    actions.push(repo_action(
                        "Next Typegen",
                        "Generate Next.js typed route definitions",
                        "npx",
                        &["next", "typegen"],
                        StackKind::NextJs,
                        Some(dir.clone()),
                        false,
                    ));
                    actions.push(repo_action(
                        "Next Info",
                        "Show Next.js, Node.js, and dependency diagnostics",
                        "npx",
                        &["next", "info"],
                        StackKind::NextJs,
                        Some(dir.clone()),
                        false,
                    ));
                }
                if deps_contains("@biomejs/biome") || dir.join("biome.json").is_file() {
                    actions.push(repo_action(
                        "Biome Check",
                        "Run Biome lint and format check (read-only)",
                        "npx",
                        &["@biomejs/biome", "check", "."],
                        svc_stack.clone(),
                        Some(dir.clone()),
                        false,
                    ));
                }
                if dir.join(".gitleaks.toml").is_file() {
                    actions.push(repo_action(
                        "Gitleaks Scan",
                        "Scan repository for accidentally committed secrets",
                        "gitleaks",
                        &["detect", "--source", ".", "--no-banner"],
                        svc_stack.clone(),
                        Some(dir.clone()),
                        false,
                    ));
                }
            }
            if dir == root && (is_expo || is_react_native) {
                let push_script =
                    |acts: &mut Vec<CustomAction>, script: &str, title: &str, desc: &str| {
                        if scripts.contains_key(script) {
                            let args: Vec<&str> = match pm_bin {
                                "npm" | "bun" => vec!["run", script],
                                _ => vec![script],
                            };
                            acts.push(repo_action(
                                title,
                                desc,
                                pm_bin,
                                &args,
                                svc_stack.clone(),
                                Some(dir.clone()),
                                false,
                            ));
                        }
                    };
                push_script(
                    actions,
                    "typecheck",
                    "Typecheck",
                    "Run TypeScript type check",
                );
                push_script(
                    actions,
                    "lint:strict",
                    "Strict Lint",
                    "Run strict ESLint check",
                );
                push_script(
                    actions,
                    "ios",
                    "Run iOS",
                    "Build and launch on iOS Simulator",
                );
                push_script(
                    actions,
                    "android",
                    "Run Android",
                    "Build and launch on Android Emulator",
                );
                push_script(
                    actions,
                    "web",
                    "Web Preview",
                    "Start web development preview",
                );

                if is_expo {
                    if !scripts.contains_key("ios") {
                        actions.push(repo_action(
                            "iOS Simulator",
                            "Start Expo and open iOS Simulator",
                            "npx",
                            &["expo", "start", "--ios"],
                            StackKind::Expo,
                            Some(dir.clone()),
                            false,
                        ));
                    }
                    if !scripts.contains_key("android") {
                        actions.push(repo_action(
                            "Android Emulator",
                            "Start Expo and open Android Emulator",
                            "npx",
                            &["expo", "start", "--android"],
                            StackKind::Expo,
                            Some(dir.clone()),
                            false,
                        ));
                    }
                    if !scripts.contains_key("web") {
                        actions.push(repo_action(
                            "Web Preview",
                            "Start Expo Web server",
                            "npx",
                            &["expo", "start", "--web"],
                            StackKind::Expo,
                            Some(dir.clone()),
                            false,
                        ));
                    }
                    actions.push(repo_action(
                        "Clear Metro Cache",
                        "Start Expo with a clean Metro bundler cache",
                        "npx",
                        &["expo", "start", "--clear"],
                        StackKind::Expo,
                        Some(dir.clone()),
                        false,
                    ));
                    actions.push(repo_action(
                        "Start Tunnel (QR)",
                        "Expose Expo Metro via an external tunnel URL (review first)",
                        "npx",
                        &["expo", "start", "--tunnel"],
                        StackKind::Expo,
                        Some(dir.clone()),
                        false,
                    ));
                    actions.push(repo_action(
                        "Expo Doctor",
                        "Diagnose Expo project configuration and dependency issues",
                        "npx",
                        &["expo-doctor"],
                        StackKind::Expo,
                        Some(dir.clone()),
                        false,
                    ));
                    actions.push(repo_action(
                        "Check Expo Deps",
                        "Check package versions compatible with current Expo SDK",
                        "npx",
                        &["expo", "install", "--check"],
                        StackKind::Expo,
                        Some(dir.clone()),
                        false,
                    ));
                    if deps_contains("expo-dev-client") {
                        actions.push(repo_action(
                            "Dev Client Mode",
                            "Start Expo targeting a custom expo-dev-client build",
                            "npx",
                            &["expo", "start", "--dev-client"],
                            StackKind::Expo,
                            Some(dir.clone()),
                            false,
                        ));
                    }
                    actions.push(repo_action(
                        "Export Static Bundle",
                        "Export JS bundle and assets locally via Metro (dist/)",
                        "npx",
                        &["expo", "export"],
                        StackKind::Expo,
                        Some(dir.clone()),
                        false,
                    ));
                    if dir.join(".maestro").is_dir() {
                        actions.push(repo_action(
                            "Maestro E2E",
                            "Run Maestro mobile UI E2E flows in .maestro/",
                            "maestro",
                            &["test", ".maestro"],
                            StackKind::Expo,
                            Some(dir.clone()),
                            false,
                        ));
                    }
                    for (script, title, desc) in [
                        ("test:coverage", "Test Coverage", "Run tests with coverage"),
                        ("test:ci", "CI Tests", "Run CI test suite"),
                        (
                            "test:e2e:router",
                            "E2E Router Tests",
                            "Run Expo Router end-to-end tests",
                        ),
                        ("check:quality", "Quality Check", "Run project quality gate"),
                        ("quality", "Full Quality", "Run full quality verification"),
                        (
                            "build:validate",
                            "Validate Build",
                            "Validate Expo config and production JS export",
                        ),
                    ] {
                        push_script(actions, script, title, desc);
                    }
                } else {
                    actions.push(repo_action(
                        "Reset Metro Cache",
                        "Start React Native Metro with --reset-cache",
                        "npx",
                        &["react-native", "start", "--reset-cache"],
                        StackKind::ReactNative,
                        Some(dir.clone()),
                        false,
                    ));
                }
            }
        }
    }
}

fn collect_node_packages(root: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![root.to_owned()];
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
    if patterns.is_empty()
        && let Ok(raw) = fs::read_to_string(root.join("package.json"))
        && let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw)
    {
        if let Some(arr) = json.get("workspaces").and_then(|v| v.as_array()) {
            for item in arr {
                if let Some(s) = item.as_str() {
                    patterns.push(s.to_string());
                }
            }
        } else if let Some(arr) = json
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

    for pat in patterns {
        if pat.starts_with('!') || pat.contains("..") {
            continue;
        }
        let cleaned = pat.trim_end_matches("/*").trim_end_matches("/**");
        let base = root.join(cleaned);
        if !base.is_dir() {
            continue;
        }
        if pat.ends_with('*') {
            if let Ok(entries) = fs::read_dir(&base) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() && p.join("package.json").is_file() && !dirs.contains(&p) {
                        dirs.push(p);
                    }
                }
            }
        } else if base.join("package.json").is_file() && !dirs.contains(&base) {
            dirs.push(base);
        }
    }
    dirs
}

fn extract_port_from_script(script: &str) -> Option<u16> {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:--port|-p|--PORT|PORT=)\s*(\d{2,5})").expect("valid regex")
    });
    RE.captures(script)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u16>().ok())
}

fn detect_php(
    root: &Path,
    project_id: &str,
    stacks: &mut Vec<StackKind>,
    services: &mut Vec<ServiceConfig>,
    actions: &mut Vec<CustomAction>,
) {
    let is_laravel = root.join("artisan").is_file();
    let composer_raw = fs::read_to_string(root.join("composer.json")).unwrap_or_default();
    let has_php_files = root.join("index.php").is_file()
        || root.join("public/index.php").is_file()
        || root.join("composer.json").is_file();

    if is_laravel {
        stacks.push(StackKind::Laravel);
        services.push(unapproved_service(
            project_id,
            "Laravel Server".to_string(),
            StackKind::Laravel,
            "php",
            vec![
                "artisan".into(),
                "serve".into(),
                "--host=127.0.0.1".into(),
                "--port=8000".into(),
            ],
            false,
            root.to_owned(),
            Some(8000),
            CommandSource::RepoDetected,
            "Detected from artisan file",
        ));

        let uses_horizon = composer_raw.contains("laravel/horizon");
        if uses_horizon {
            stacks.push(StackKind::LaravelHorizon);
            services.push(unapproved_service(
                project_id,
                "Laravel Horizon".to_string(),
                StackKind::LaravelHorizon,
                "php",
                vec!["artisan".into(), "horizon".into()],
                false,
                root.to_owned(),
                None,
                CommandSource::RepoDetected,
                "Detected laravel/horizon in composer.json",
            ));
        } else {
            stacks.push(StackKind::LaravelQueue);
            services.push(unapproved_service(
                project_id,
                "Laravel Queue Worker".to_string(),
                StackKind::LaravelQueue,
                "php",
                vec!["artisan".into(), "queue:work".into(), "--tries=3".into()],
                false,
                root.to_owned(),
                None,
                CommandSource::RepoDetected,
                "Detected Laravel project queue worker",
            ));
        }

        actions.push(repo_action(
            "Artisan Migrate",
            "Run pending Laravel database migrations",
            "php",
            &["artisan", "migrate"],
            StackKind::Laravel,
            Some(root.to_owned()),
            false,
        ));
        actions.push(repo_action(
            "Migrate Status",
            "Inspect status of each database migration",
            "php",
            &["artisan", "migrate:status"],
            StackKind::Laravel,
            Some(root.to_owned()),
            false,
        ));
        actions.push(repo_action(
            "Route List",
            "Display registered Laravel routes",
            "php",
            &["artisan", "route:list"],
            StackKind::Laravel,
            Some(root.to_owned()),
            false,
        ));
        actions.push(repo_action(
            "App About",
            "Show Laravel environment, driver & cache summary",
            "php",
            &["artisan", "about"],
            StackKind::Laravel,
            Some(root.to_owned()),
            false,
        ));
        if composer_raw.contains("pestphp/pest") {
            actions.push(repo_action(
                "Artisan Test",
                "Run Laravel test suite via Pest",
                "./vendor/bin/pest",
                &[],
                StackKind::Laravel,
                Some(root.to_owned()),
                false,
            ));
        } else {
            actions.push(repo_action(
                "Artisan Test",
                "Run Laravel automated test suite",
                "php",
                &["artisan", "test"],
                StackKind::Laravel,
                Some(root.to_owned()),
                false,
            ));
        }
        actions.push(repo_action(
            "Optimize Clear",
            "Clear cached Laravel config, routes, and views",
            "php",
            &["artisan", "optimize:clear"],
            StackKind::Laravel,
            Some(root.to_owned()),
            false,
        ));
        actions.push(repo_action(
            "Config Clear",
            "Remove Laravel configuration cache file",
            "php",
            &["artisan", "config:clear"],
            StackKind::Laravel,
            Some(root.to_owned()),
            false,
        ));
        actions.push(repo_action(
            "Cache Clear",
            "Flush Laravel application cache",
            "php",
            &["artisan", "cache:clear"],
            StackKind::Laravel,
            Some(root.to_owned()),
            false,
        ));
        if composer_raw.contains("laravel/pint") {
            actions.push(repo_action(
                "Pint Check",
                "Check PHP code style with Laravel Pint (read-only)",
                "./vendor/bin/pint",
                &["--test"],
                StackKind::Laravel,
                Some(root.to_owned()),
                false,
            ));
        }
        if root.join("composer.json").is_file() {
            if let Ok(cj) = serde_json::from_str::<serde_json::Value>(&composer_raw)
                && cj.get("scripts").and_then(|s| s.get("dev")).is_some()
            {
                actions.push(repo_action(
                    "Composer Dev",
                    "Run Laravel's composer.json `dev` concurrent workflow",
                    "composer",
                    &["dev"],
                    StackKind::Laravel,
                    Some(root.to_owned()),
                    false,
                ));
            }
            actions.push(repo_action(
                "Composer Validate",
                "Validate composer.json and lockfile consistency",
                "composer",
                &["validate"],
                StackKind::Laravel,
                Some(root.to_owned()),
                false,
            ));
            actions.push(repo_action(
                "Composer Audit",
                "Scan composer.lock for known PHP security advisories",
                "composer",
                &["audit"],
                StackKind::Laravel,
                Some(root.to_owned()),
                false,
            ));
        }
        if composer_raw.contains("laravel/horizon") {
            actions.push(repo_action(
                "Horizon Status",
                "Check Laravel Horizon queue supervisor status",
                "php",
                &["artisan", "horizon:status"],
                StackKind::Laravel,
                Some(root.to_owned()),
                false,
            ));
        }
        if composer_raw.contains("laravel/pail") {
            actions.push(repo_action(
                "Laravel Pail",
                "Tail structured Laravel logs with Pail",
                "php",
                &["artisan", "pail"],
                StackKind::Laravel,
                Some(root.to_owned()),
                false,
            ));
        }
        if composer_raw.contains("laravel/reverb") {
            let rport = crate::stack_workbench::detect_reverb_port(root);
            services.push(unapproved_service(
                project_id,
                "Laravel Reverb".to_string(),
                StackKind::Laravel,
                "php",
                vec![
                    "artisan".into(),
                    "reverb:start".into(),
                    "--host=127.0.0.1".into(),
                    format!("--port={rport}"),
                ],
                false,
                root.to_owned(),
                Some(rport),
                CommandSource::RepoDetected,
                "Detected laravel/reverb WebSocket server in composer.json",
            ));
        }
    } else if has_php_files {
        stacks.push(StackKind::PhpBuiltin);
        let docroot = if root.join("public").is_dir() {
            "public"
        } else {
            "."
        };
        services.push(unapproved_service(
            project_id,
            "PHP Built-in Server".to_string(),
            StackKind::PhpBuiltin,
            "php",
            vec![
                "-S".into(),
                "127.0.0.1:8080".into(),
                "-t".into(),
                docroot.into(),
            ],
            false,
            root.to_owned(),
            Some(8080),
            CommandSource::RepoDetected,
            "Detected PHP entry point or composer.json",
        ));
        if root.join("composer.json").is_file() {
            actions.push(repo_action(
                "Composer Validate",
                "Validate composer.json and lockfile consistency",
                "composer",
                &["validate"],
                StackKind::PhpBuiltin,
                Some(root.to_owned()),
                false,
            ));
            actions.push(repo_action(
                "Composer Audit",
                "Scan composer.lock for known PHP security advisories",
                "composer",
                &["audit"],
                StackKind::PhpBuiltin,
                Some(root.to_owned()),
                false,
            ));
        }
        if composer_raw.contains("phpunit/phpunit") {
            actions.push(repo_action(
                "PHPUnit Test",
                "Run PHPUnit test suite",
                "./vendor/bin/phpunit",
                &[],
                StackKind::PhpBuiltin,
                Some(root.to_owned()),
                false,
            ));
        }
        if composer_raw.contains("phpstan/phpstan") {
            actions.push(repo_action(
                "PHPStan",
                "Run PHPStan static analysis",
                "./vendor/bin/phpstan",
                &["analyse"],
                StackKind::PhpBuiltin,
                Some(root.to_owned()),
                false,
            ));
        }
        let lint_target = if root.join("public/index.php").is_file() {
            Some("public/index.php")
        } else if root.join("index.php").is_file() {
            Some("index.php")
        } else {
            None
        };
        if let Some(entry) = lint_target {
            actions.push(repo_action(
                "PHP Syntax Check",
                "Check entry point PHP syntax",
                "php",
                &["-l", entry],
                StackKind::PhpBuiltin,
                Some(root.to_owned()),
                false,
            ));
        }
    }
}

fn detect_rust(
    root: &Path,
    project_id: &str,
    stacks: &mut Vec<StackKind>,
    services: &mut Vec<ServiceConfig>,
    actions: &mut Vec<CustomAction>,
) {
    let cargo_path = root.join("Cargo.toml");
    if !cargo_path.is_file() {
        // Scan 1-level subdirectories for nested Cargo crates (including folders with spaces,
        // e.g. `gurukhojo_mvp/tutor_api` and `gurukhojo_mvp/tutor_api _leads`).
        if let Ok(entries) = fs::read_dir(root) {
            let mut subdirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            subdirs.sort();
            let mut found_nested = false;
            for sub in subdirs {
                let name = sub.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                if name.starts_with('.')
                    || matches!(name, "node_modules" | "target" | "dist" | "build")
                    || !sub.is_dir()
                    || !sub.join("Cargo.toml").is_file()
                {
                    continue;
                }
                found_nested = true;
                let sub_raw = fs::read_to_string(sub.join("Cargo.toml")).unwrap_or_default();
                let sub_tbl: toml::Table = sub_raw.parse().unwrap_or_default();
                let crate_name = sub_tbl
                    .get("package")
                    .and_then(|p| p.get("name"))
                    .and_then(|n| n.as_str())
                    .unwrap_or(name)
                    .to_string();
                let port = crate::stack_workbench::detect_rust_port(&sub);
                services.push(unapproved_service(
                    project_id,
                    format!("cargo run ({crate_name})"),
                    StackKind::RustCargo,
                    "cargo",
                    vec!["run".into()],
                    false,
                    sub.clone(),
                    port,
                    CommandSource::RepoDetected,
                    &format!("Detected nested Rust crate in '{name}/'"),
                ));
            }
            if found_nested {
                stacks.push(StackKind::RustCargo);
            }
        }
        return;
    }
    let raw = fs::read_to_string(&cargo_path).unwrap_or_default();
    let parsed: toml::Table = raw.parse().unwrap_or_default();
    stacks.push(StackKind::RustCargo);

    let has_bin = root.join("src/main.rs").is_file() || parsed.contains_key("bin");
    let rust_port = crate::stack_workbench::detect_rust_port(root);
    if has_bin {
        services.push(unapproved_service(
            project_id,
            "Cargo Run".to_string(),
            StackKind::RustCargo,
            "cargo",
            vec!["run".into()],
            false,
            root.to_owned(),
            rust_port,
            CommandSource::RepoDetected,
            "Detected Rust binary crate in Cargo.toml",
        ));
        services.push(unapproved_service(
            project_id,
            "Cargo Watch".to_string(),
            StackKind::RustCargoWatch,
            "cargo",
            vec!["watch".into(), "-x".into(), "run".into()],
            false,
            root.to_owned(),
            rust_port,
            CommandSource::RepoDetected,
            "Detected Rust binary crate (requires cargo-watch installed)",
        ));
    } else if let Some(members) = parsed
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(|m| m.as_array())
    {
        let pats: Vec<String> = members
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
        for member_dir in crate::stack_workbench::expand_rust_workspace_members(root, &pats) {
            if member_dir.join("src/main.rs").is_file() {
                let pkg_name = fs::read_to_string(member_dir.join("Cargo.toml"))
                    .ok()
                    .and_then(|t| t.parse::<toml::Table>().ok())
                    .and_then(|tbl| {
                        tbl.get("package")
                            .and_then(|p| p.get("name"))
                            .and_then(|n| n.as_str())
                            .map(str::to_string)
                    })
                    .or_else(|| {
                        member_dir
                            .file_name()
                            .and_then(|n| n.to_str())
                            .map(str::to_string)
                    })
                    .unwrap_or_else(|| "app".to_string());
                let member_port = crate::stack_workbench::detect_rust_port(&member_dir);
                services.push(unapproved_service(
                    project_id,
                    format!("cargo run ({pkg_name})"),
                    StackKind::RustCargo,
                    "cargo",
                    vec!["run".into(), "-p".into(), pkg_name],
                    false,
                    root.to_owned(),
                    member_port,
                    CommandSource::RepoDetected,
                    "Detected Rust workspace binary member",
                ));
            }
        }
    }

    if root.join("Trunk.toml").is_file() {
        services.push(unapproved_service(
            project_id,
            "Trunk Serve (WASM)".to_string(),
            StackKind::RustCargo,
            "trunk",
            vec!["serve".into()],
            false,
            root.to_owned(),
            Some(8080),
            CommandSource::RepoDetected,
            "Detected Trunk.toml WASM web app",
        ));
    }

    actions.push(repo_action(
        "Cargo Check",
        "Fast type-check across all targets without linking",
        "cargo",
        &["check", "--all-targets"],
        StackKind::RustCargo,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Cargo Test",
        "Run workspace test suite",
        "cargo",
        &["test"],
        StackKind::RustCargo,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Cargo Clippy",
        "Run clippy linter",
        "cargo",
        &["clippy", "--all-targets"],
        StackKind::RustCargo,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Cargo Fmt Check",
        "Verify rustfmt formatting without modifying files",
        "cargo",
        &["fmt", "--all", "--", "--check"],
        StackKind::RustCargo,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Cargo Build Release",
        "Build optimized release binaries",
        "cargo",
        &["build", "--release"],
        StackKind::RustCargo,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Cargo Doc",
        "Build crate documentation without dependencies",
        "cargo",
        &["doc", "--no-deps"],
        StackKind::RustCargo,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Cargo Tree",
        "Show top-level crate dependency tree",
        "cargo",
        &["tree", "--depth", "1"],
        StackKind::RustCargo,
        Some(root.to_owned()),
        false,
    ));
    if root.join(".config/nextest.toml").is_file() {
        actions.push(repo_action(
            "Cargo Nextest",
            "Run workspace tests in parallel with cargo-nextest",
            "cargo",
            &["nextest", "run", "--workspace"],
            StackKind::RustCargo,
            Some(root.to_owned()),
            false,
        ));
    }
}

fn detect_docker_compose(
    root: &Path,
    project_id: &str,
    stacks: &mut Vec<StackKind>,
    services: &mut Vec<ServiceConfig>,
    actions: &mut Vec<CustomAction>,
    warnings: &mut Vec<String>,
) {
    let compose_names = [
        "compose.yml",
        "compose.yaml",
        "docker-compose.yml",
        "docker-compose.yaml",
    ];
    let Some(compose_file) = compose_names
        .iter()
        .map(|n| root.join(n))
        .find(|p| p.is_file())
    else {
        return;
    };

    stacks.push(StackKind::DockerCompose);
    let file_name = compose_file
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("compose.yml")
        .to_string();

    if let Ok(raw) = fs::read_to_string(&compose_file) {
        match serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&raw) {
            Ok(yaml) => {
                if let Some(svcs) = yaml.get("services").and_then(|v| v.as_mapping()) {
                    for (k, v) in svcs {
                        let Some(svc_name) = k.as_str() else {
                            continue;
                        };
                        let port = v
                            .get("ports")
                            .and_then(|p| p.as_sequence())
                            .and_then(|seq| seq.first())
                            .and_then(parse_compose_host_port);
                        let profiles: Vec<&str> = v
                            .get("profiles")
                            .and_then(|p| p.as_sequence())
                            .map(|seq| seq.iter().filter_map(|i| i.as_str()).collect())
                            .unwrap_or_default();
                        let note = if profiles.is_empty() {
                            format!("Detected Docker Compose v2 service in {file_name}")
                        } else {
                            format!(
                                "Detected in {file_name} (requires --profile {})",
                                profiles.join(" / ")
                            )
                        };
                        services.push(unapproved_service(
                            project_id,
                            format!("compose: {svc_name}"),
                            StackKind::DockerCompose,
                            "docker",
                            vec![
                                "compose".into(),
                                "-f".into(),
                                file_name.clone(),
                                "up".into(),
                                svc_name.to_string(),
                            ],
                            false,
                            root.to_owned(),
                            port,
                            CommandSource::RepoDetected,
                            &note,
                        ));
                    }
                }
            }
            Err(e) => warnings.push(format!("Could not parse {file_name}: {e}")),
        }
    }

    actions.push(repo_action(
        "Compose Up (Detached)",
        "Start all Docker Compose services in detached mode",
        "docker",
        &["compose", "-f", &file_name, "up", "-d"],
        StackKind::DockerCompose,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Compose Status",
        "Show status and ports of Docker Compose containers",
        "docker",
        &["compose", "-f", &file_name, "ps"],
        StackKind::DockerCompose,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Validate Compose",
        "Validate Compose syntax and interpolation quietly (`config --quiet`)",
        "docker",
        &["compose", "-f", &file_name, "config", "--quiet"],
        StackKind::DockerCompose,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Compose Config",
        "Validate and inspect resolved Compose configuration",
        "docker",
        &["compose", "-f", &file_name, "config"],
        StackKind::DockerCompose,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Compose Logs",
        "View recent logs from all Compose services (tail 100)",
        "docker",
        &["compose", "-f", &file_name, "logs", "--tail=100"],
        StackKind::DockerCompose,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Compose Build",
        "Build or rebuild Compose service images",
        "docker",
        &["compose", "-f", &file_name, "build"],
        StackKind::DockerCompose,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Compose Pull",
        "Pull latest images for Compose services",
        "docker",
        &["compose", "-f", &file_name, "pull"],
        StackKind::DockerCompose,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Compose Restart",
        "Restart running Docker Compose services",
        "docker",
        &["compose", "-f", &file_name, "restart"],
        StackKind::DockerCompose,
        Some(root.to_owned()),
        false,
    ));
    actions.push(repo_action(
        "Compose Down",
        "Stop and remove Docker Compose containers",
        "docker",
        &["compose", "-f", &file_name, "down"],
        StackKind::DockerCompose,
        Some(root.to_owned()),
        false,
    ));
}

fn parse_compose_host_port(val: &serde_yaml_ng::Value) -> Option<u16> {
    crate::stack_workbench::parse_compose_host_port(val)
}

fn detect_python(
    root: &Path,
    project_id: &str,
    stacks: &mut Vec<StackKind>,
    services: &mut Vec<ServiceConfig>,
    actions: &mut Vec<CustomAction>,
) {
    let py_bin = if root.join(".venv/bin/python").is_file() {
        ".venv/bin/python"
    } else if root.join("venv/bin/python").is_file() {
        "venv/bin/python"
    } else {
        "python3"
    };

    // MkDocs documentation site (e.g. `gurukhojo/mkdocs.yml`)
    if root.join("mkdocs.yml").is_file() || root.join("mkdocs.yaml").is_file() {
        stacks.push(StackKind::MkDocs);
        services.push(unapproved_service(
            project_id,
            "MkDocs Server".to_string(),
            StackKind::MkDocs,
            "mkdocs",
            vec!["serve".into(), "--dev-addr".into(), "127.0.0.1:8000".into()],
            false,
            root.to_owned(),
            Some(8000),
            CommandSource::RepoDetected,
            "Detected mkdocs.yml documentation site",
        ));
        actions.push(repo_action(
            "MkDocs Build",
            "Build static documentation site strictly",
            "mkdocs",
            &["build", "--strict"],
            StackKind::MkDocs,
            Some(root.to_owned()),
            false,
        ));
    }

    let has_pyproject = root.join("pyproject.toml").is_file();
    let has_reqs = ["requirements.txt", "requirements-dev.txt", "Pipfile"]
        .iter()
        .any(|f| root.join(f).is_file());
    let has_manage_py = root.join("manage.py").is_file();

    let mut top_py_scripts: Vec<PathBuf> = fs::read_dir(root)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension().and_then(|e| e.to_str()) == Some("py")
                && !matches!(
                    p.file_name().and_then(|n| n.to_str()),
                    Some("setup.py" | "__init__.py" | "manage.py")
                )
        })
        .collect();
    top_py_scripts.sort();

    if !has_pyproject && !has_reqs && !has_manage_py && top_py_scripts.is_empty() {
        return;
    }

    let mut haystack = String::new();
    for f in [
        "pyproject.toml",
        "requirements.txt",
        "requirements-dev.txt",
        "Pipfile",
    ] {
        if let Ok(t) = fs::read_to_string(root.join(f)) {
            haystack.push_str(&t.to_lowercase());
            haystack.push('\n');
        }
    }
    for sp in top_py_scripts.iter().take(5) {
        if let Ok(t) = fs::read_to_string(sp) {
            haystack.push_str(&t.chars().take(2048).collect::<String>().to_lowercase());
            haystack.push('\n');
        }
    }

    let is_django = has_manage_py;
    let is_fastapi = haystack.contains("fastapi");
    let is_flask = !is_fastapi && haystack.contains("flask");

    if is_django {
        stacks.push(StackKind::Django);
        services.push(unapproved_service(
            project_id,
            "Django Dev Server".to_string(),
            StackKind::Django,
            py_bin,
            vec![
                "manage.py".into(),
                "runserver".into(),
                "127.0.0.1:8000".into(),
            ],
            false,
            root.to_owned(),
            Some(8000),
            CommandSource::RepoDetected,
            "Detected Django manage.py",
        ));
        actions.push(repo_action(
            "Django Check",
            "Run Django system checks",
            py_bin,
            &["manage.py", "check"],
            StackKind::Django,
            Some(root.to_owned()),
            false,
        ));
        actions.push(repo_action(
            "Django Migrate",
            "Apply pending Django database migrations",
            py_bin,
            &["manage.py", "migrate"],
            StackKind::Django,
            Some(root.to_owned()),
            false,
        ));
        actions.push(repo_action(
            "Django Test",
            "Run Django test suite",
            py_bin,
            &["manage.py", "test"],
            StackKind::Django,
            Some(root.to_owned()),
            false,
        ));
    } else if is_fastapi {
        stacks.push(StackKind::FastApi);
        let entry = top_py_scripts
            .iter()
            .find(|p| {
                matches!(
                    p.file_name().and_then(|n| n.to_str()),
                    Some("main.py" | "app.py")
                )
            })
            .and_then(|p| p.file_stem().and_then(|s| s.to_str()))
            .unwrap_or("main");
        services.push(unapproved_service(
            project_id,
            "FastAPI (Uvicorn)".to_string(),
            StackKind::FastApi,
            "uvicorn",
            vec![
                format!("{entry}:app"),
                "--host".into(),
                "127.0.0.1".into(),
                "--port".into(),
                "8000".into(),
                "--reload".into(),
            ],
            false,
            root.to_owned(),
            Some(8000),
            CommandSource::RepoDetected,
            "Detected FastAPI dependency or import",
        ));
    } else if is_flask {
        stacks.push(StackKind::Flask);
        services.push(unapproved_service(
            project_id,
            "Flask Dev Server".to_string(),
            StackKind::Flask,
            "flask",
            vec![
                "run".into(),
                "--host".into(),
                "127.0.0.1".into(),
                "--port".into(),
                "5000".into(),
            ],
            false,
            root.to_owned(),
            Some(5000),
            CommandSource::RepoDetected,
            "Detected Flask dependency or import",
        ));
    } else {
        stacks.push(StackKind::Python);
        if let Some(script) = top_py_scripts.first()
            && let Some(fname) = script.file_name().and_then(|n| n.to_str())
        {
            services.push(unapproved_service(
                project_id,
                format!("Python ({fname})"),
                StackKind::Python,
                py_bin,
                vec![fname.to_string()],
                false,
                root.to_owned(),
                None,
                CommandSource::RepoDetected,
                &format!("Detected Python entry script '{fname}'"),
            ));
            actions.push(repo_action(
                "Python Syntax Check",
                "Compile-check entry script without executing it",
                py_bin,
                &["-m", "py_compile", fname],
                StackKind::Python,
                Some(root.to_owned()),
                false,
            ));
        }
    }

    if haystack.contains("pytest") {
        actions.push(repo_action(
            "Pytest",
            "Run Python test suite with pytest",
            "pytest",
            &[],
            StackKind::Python,
            Some(root.to_owned()),
            false,
        ));
    }
    if haystack.contains("ruff") {
        actions.push(repo_action(
            "Ruff Check",
            "Run Ruff linter across Python files",
            "ruff",
            &["check", "."],
            StackKind::Python,
            Some(root.to_owned()),
            false,
        ));
    }
}

fn detect_makefile(root: &Path, stacks: &mut Vec<StackKind>, actions: &mut Vec<CustomAction>) {
    let mf = root.join("Makefile");
    if !mf.is_file() {
        return;
    }
    let Ok(raw) = fs::read_to_string(&mf) else {
        return;
    };
    static RE_TARGET: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^([a-zA-Z0-9_-]+)\s*:").expect("valid"));
    let targets: Vec<String> = RE_TARGET
        .captures_iter(&raw)
        .map(|c| c[1].to_string())
        .collect();
    if targets.is_empty() {
        return;
    }
    stacks.push(StackKind::Makefile);
    for (target, title, desc) in [
        ("dev", "Make dev", "Run Makefile `dev` target"),
        ("check", "Make check", "Run Makefile `check` target"),
        ("test", "Make test", "Run Makefile `test` target"),
        (
            "test-e2e",
            "Make test-e2e",
            "Run Makefile `test-e2e` target",
        ),
        ("openapi", "Make openapi", "Run Makefile `openapi` target"),
        ("sdk-ts", "Make sdk-ts", "Generate TypeScript SDK"),
        ("sdk-py", "Make sdk-py", "Generate Python SDK"),
        (
            "docker-up",
            "Make docker-up",
            "Start Docker services via Make",
        ),
        (
            "docker-down",
            "Make docker-down",
            "Stop Docker services via Make",
        ),
    ] {
        if targets.iter().any(|t| t == target) {
            actions.push(repo_action(
                title,
                desc,
                "make",
                &[target],
                StackKind::Makefile,
                Some(root.to_owned()),
                false,
            ));
        }
    }
}

fn detect_static_site(
    root: &Path,
    project_id: &str,
    stacks: &mut Vec<StackKind>,
    services: &mut Vec<ServiceConfig>,
) {
    let has_web_server = services.iter().any(|s| {
        matches!(
            s.stack,
            Some(
                StackKind::NextJs
                    | StackKind::Vite
                    | StackKind::CreateReactApp
                    | StackKind::Laravel
                    | StackKind::PhpBuiltin
                    | StackKind::SpringBoot
                    | StackKind::Django
                    | StackKind::FastApi
                    | StackKind::Flask
                    | StackKind::MkDocs
            )
        )
    });
    if !has_web_server && root.join("index.html").is_file() {
        stacks.push(StackKind::StaticSite);
        services.push(unapproved_service(
            project_id,
            "Static HTML Server".to_string(),
            StackKind::StaticSite,
            "python3",
            vec![
                "-m".into(),
                "http.server".into(),
                "8080".into(),
                "--bind".into(),
                "127.0.0.1".into(),
            ],
            false,
            root.to_owned(),
            Some(8080),
            CommandSource::RepoDetected,
            "Detected index.html static web site",
        ));
    }
}

fn detect_custom_toml(
    root: &Path,
    project_id: &str,
    detectors: &[CustomDetectorDef],
    stacks: &mut Vec<StackKind>,
    services: &mut Vec<ServiceConfig>,
) {
    for det in detectors {
        let markers_ok = !det.marker_files.is_empty()
            && det.marker_files.iter().all(|rel| {
                resolve_within_root(root, Path::new(rel))
                    .map(|p| p.is_file())
                    .unwrap_or(false)
            });
        if !markers_ok {
            continue;
        }
        if let Some(ref cm) = det.content_match {
            let matches = resolve_within_root(root, Path::new(&cm.file))
                .ok()
                .and_then(|p| fs::read_to_string(p).ok())
                .is_some_and(|txt| txt.contains(&cm.contains));
            if !matches {
                continue;
            }
        }
        let label = det.stack_label.clone().unwrap_or_else(|| det.name.clone());
        let stack = StackKind::Custom(label);
        stacks.push(stack.clone());
        services.push(unapproved_service(
            project_id,
            det.service_name.clone(),
            stack,
            &det.command,
            det.args.clone(),
            det.use_shell,
            root.to_owned(),
            det.default_port,
            CommandSource::CustomDetector,
            &format!("Matched custom detector '{}'", det.name),
        ));
    }
}

fn dedup_stacks(stacks: &mut Vec<StackKind>) {
    let mut seen = Vec::new();
    for s in stacks.drain(..) {
        if !seen.contains(&s) {
            seen.push(s);
        }
    }
    *stacks = seen;
}
