use devpanel_core::config::{AppPaths, ConfigStore, validate_app_config};
use devpanel_core::doctor::{
    CheckSeverity, diagnose_failure, format_redacted_diagnostics_report, run_doctor,
};
use devpanel_core::models::{
    AppConfig, CustomActionsConfig, CustomDetectorsConfig, LogStream, ProfilesConfig,
    SystemServicesConfig,
};
use devpanel_core::process::logs::parse_ansi_line;
use devpanel_core::runtimes::RuntimeInventory;
use devpanel_core::security::SecretRedactor;
use devpanel_core::security::cmd_safety::analyze_command;
use devpanel_core::system::DockerStatusReport;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned()
}

#[test]
fn doctor_and_failure_diagnosis_cover_real_developer_errors() {
    let dir = TempDir::new().unwrap();
    let paths = AppPaths::from_override_root(dir.path().to_path_buf());
    paths.ensure_dirs().unwrap();
    let docker = DockerStatusReport {
        cli_path: Some("/opt/homebrew/bin/docker".into()),
        active_context: Some("colima".into()),
        any_daemon_ready: false,
        runtimes: Vec::new(),
        summary_warning: Some("No Docker daemon responding. Run `colima start`.".into()),
    };
    let report = run_doctor(
        &paths,
        true,
        "/bin/zsh",
        true,
        &[],
        &BTreeMap::new(),
        &[],
        &[],
        &docker,
        &RuntimeInventory::default(),
    );
    assert!(report.checks.iter().any(|c| c.id == "docker"));
    assert!(
        report
            .checks
            .iter()
            .any(|c| c.id == "mcp-uds" && c.severity == CheckSeverity::Ok)
    );

    let redactor = SecretRedactor::new();
    redactor.register_secret("secret_in_report_123");
    let text = format_redacted_diagnostics_report(&report, "0.1.0", &redactor);
    assert!(text.contains("DevPanel v0.1.0 Diagnostics Report"));
    assert!(!text.contains("secret_in_report_123"));

    assert_eq!(
        diagnose_failure("Error: listen EADDRINUSE :::3000", &[])
            .unwrap()
            .code,
        "port_in_use"
    );
    assert_eq!(
        diagnose_failure(
            "",
            &["Cannot connect to the Docker daemon at unix:///var/run/docker.sock".into()]
        )
        .unwrap()
        .code,
        "docker_unavailable"
    );
    assert_eq!(
        diagnose_failure("UnsupportedClassVersionError", &[])
            .unwrap()
            .code,
        "java_version_mismatch"
    );
    assert_eq!(
        diagnose_failure("Error: Cannot find module 'next'", &[])
            .unwrap()
            .code,
        "node_deps_missing"
    );
    assert_eq!(
        diagnose_failure("Failed to spawn 'mvn': No such file or directory", &[])
            .unwrap()
            .code,
        "binary_not_found"
    );
    assert_eq!(
        diagnose_failure("ECONNREFUSED 127.0.0.1:3306", &[])
            .unwrap()
            .code,
        "upstream_refused"
    );
    assert!(diagnose_failure("everything is fine", &[]).is_none());
}

#[test]
fn backup_restore_validates_schema_and_blocks_traversal() {
    let dir = TempDir::new().unwrap();
    let paths = AppPaths::from_override_root(dir.path().to_path_buf());
    let store = ConfigStore::new(paths.clone());

    let mut cfg = AppConfig::default();
    cfg.general.log_buffer_lines = 4_200;
    store.save_app(&cfg).unwrap();

    // Trigger a backup by saving a newer config.
    cfg.general.log_buffer_lines = 8_000;
    store.save_app(&cfg).unwrap();

    let backups = store.list_backups();
    assert!(!backups.is_empty(), "Expected backup file created on save");
    let target = store.restore_backup(&backups[0]).unwrap();
    assert_eq!(target, paths.config_file);

    let reloaded = store.load_all().unwrap();
    assert_eq!(reloaded.app.general.log_buffer_lines, 4_200);

    // Path traversal outside backups_dir must be rejected.
    let outside = dir.path().join("evil.toml");
    fs::write(&outside, "schema_version = 1\n").unwrap();
    assert!(store.restore_backup(&outside).is_err());
    assert!(store.restore_backup(Path::new("../../etc/passwd")).is_err());
}

#[test]
fn ansi_fast_path_matches_plain_lines_cleanly() {
    let (spans_plain, plain) = parse_ansi_line("Server listening on http://127.0.0.1:3000");
    assert_eq!(plain, "Server listening on http://127.0.0.1:3000");
    assert_eq!(spans_plain.len(), 1);
    assert!(spans_plain[0].fg.is_none());

    let (spans_ansi, plain_ansi) = parse_ansi_line("\x1b[32mOK\x1b[0m ready");
    assert_eq!(plain_ansi, "OK ready");
    assert!(spans_ansi[0].fg.is_some());
    let _ = LogStream::Stdout;
}

#[test]
fn all_community_templates_and_examples_are_valid_and_safe_by_default() {
    let root = repo_root();

    // 1. Services template
    let svc_raw = fs::read_to_string(root.join("templates/services/infrastructure.toml")).unwrap();
    let svcs: SystemServicesConfig = toml::from_str(&svc_raw).unwrap();
    assert_eq!(svcs.schema_version, 1);
    assert!(svcs.services.len() >= 8);
    assert!(
        !svc_raw.contains("0.0.0.0"),
        "Templates must bind loopback only"
    );

    // 2. Detectors template
    let det_raw =
        fs::read_to_string(root.join("templates/detectors/community_stacks.toml")).unwrap();
    let dets: CustomDetectorsConfig = toml::from_str(&det_raw).unwrap();
    assert_eq!(dets.schema_version, 1);
    assert!(dets.detectors.len() >= 5);
    for d in &dets.detectors {
        let cmd = format!("{} {}", d.command, d.args.join(" "));
        assert!(
            !analyze_command(&cmd).is_blocked(),
            "Unsafe detector cmd: {cmd}"
        );
        assert!(
            !cmd.contains("0.0.0.0"),
            "Detector must not bind 0.0.0.0: {cmd}"
        );
    }

    // 3. Actions template — every action MUST start unapproved!
    let act_raw = fs::read_to_string(root.join("templates/actions/common_workflows.toml")).unwrap();
    let acts: CustomActionsConfig = toml::from_str(&act_raw).unwrap();
    assert_eq!(acts.schema_version, 1);
    assert!(acts.actions.len() >= 5);
    for a in &acts.actions {
        assert!(
            !a.approval.approved,
            "Template action '{}' must start unapproved",
            a.name
        );
        let cmd = format!("{} {}", a.command, a.args.join(" "));
        assert!(
            !analyze_command(&cmd).is_blocked(),
            "Unsafe action cmd: {cmd}"
        );
    }

    // 4. Profiles template
    let prof_raw =
        fs::read_to_string(root.join("templates/profiles/starter_profiles.toml")).unwrap();
    let profs: ProfilesConfig = toml::from_str(&prof_raw).unwrap();
    assert_eq!(profs.schema_version, 1);
    assert!(profs.profiles.len() >= 3);

    // 5. Example config.toml
    let ex_cfg_raw = fs::read_to_string(root.join("examples/config.toml")).unwrap();
    let ex_cfg: AppConfig = toml::from_str(&ex_cfg_raw).unwrap();
    validate_app_config(&ex_cfg).unwrap();
    assert!(!ex_cfg.lan.enabled);
    assert!(!ex_cfg.history.opted_in);
    assert!(!ex_cfg.mcp.http_enabled);

    // 6. Example MCP JSON config
    let ex_mcp_raw = fs::read_to_string(root.join("examples/mcp-claude-desktop.json")).unwrap();
    let ex_mcp: serde_json::Value = serde_json::from_str(&ex_mcp_raw).unwrap();
    assert!(
        ex_mcp
            .get("mcpServers")
            .and_then(|m| m.get("devpanel"))
            .is_some()
    );
}
