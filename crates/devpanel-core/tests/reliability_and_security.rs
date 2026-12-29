use devpanel_core::audit::AuditLog;
use devpanel_core::config::{AppPaths, ConfigStore};
use devpanel_core::models::{
    ActionStatus, CommandSource, CrashRecoveryDefaults, CustomAction, Project, RestartPolicy,
    ServiceConfig, ServiceLifecycle, StackKind,
};
use devpanel_core::process::logs::{LogQuery, LogStore};
use devpanel_core::process::platform::{capture_process_identity, is_same_process};
use devpanel_core::process::{ActionRunner, ProcessSupervisor, SupervisorConfig, SupervisorEvent};
use devpanel_core::runtime::{EngineCommand, EngineEvent, spawn_engine};
use devpanel_core::runtimes::RuntimeInventory;
use devpanel_core::security::SecretRedactor;
use devpanel_core::security::approval::{approve_action, approve_service};
use devpanel_core::shell_env::LoginShellEnv;
use devpanel_core::system::{discover_listening_ports, query_launchctl_snapshot};
use std::collections::BTreeMap;
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tokio::sync::mpsc;

fn make_shell_service(dir: &std::path::Path, id: &str, script: &str) -> ServiceConfig {
    let mut svc = ServiceConfig {
        id: id.into(),
        project_id: "proj-rel".into(),
        name: format!("Test {id}"),
        stack: Some(StackKind::Custom("Test".into())),
        command: "/bin/sh".into(),
        args: vec!["-c".into(), script.into()],
        use_shell: false,
        cwd: dir.to_owned(),
        port: None,
        url: None,
        env: BTreeMap::new(),
        env_file: None,
        depends_on: Vec::new(),
        readiness_probe: None,
        restart_policy: None,
        lan_config: Default::default(),
        source: CommandSource::UserCreated,
        approval: Default::default(),
        auto_open_browser: false,
        color_hint: None,
    };
    approve_service(&mut svc, Some("Reliability test".into()));
    svc
}

#[tokio::test]
async fn orphan_descendant_processes_are_cleaned_up_on_stop() {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(ConfigStore::new(AppPaths::from_override_root(
        dir.path().to_path_buf(),
    )));
    let redactor = Arc::new(SecretRedactor::new());
    let logs = Arc::new(LogStore::new(500, redactor.clone()));
    let audit = AuditLog::new(None, redactor.clone());
    let (tx, _rx) = mpsc::channel(64);
    let sup = ProcessSupervisor::new(
        SupervisorConfig {
            stop_grace_period: Duration::from_millis(600),
            ..Default::default()
        },
        logs.clone(),
        redactor,
        store,
        audit,
        tx,
    );

    let svc = make_shell_service(
        dir.path(),
        "orphan-svc",
        "sleep 60 & echo CHILD_PID=$!; wait",
    );
    let root_id = sup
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

    tokio::time::sleep(Duration::from_millis(300)).await;
    let lines = logs.query(&LogQuery {
        service_ids: Some(vec!["orphan-svc".into()]),
        limit: 20,
        ..Default::default()
    });
    let child_pid: u32 = lines
        .iter()
        .find_map(|l| l.plain.strip_prefix("CHILD_PID="))
        .expect("Expected CHILD_PID output")
        .trim()
        .parse()
        .unwrap();
    let child_id = capture_process_identity(child_pid).expect("Child must be alive");
    assert!(is_same_process(&child_id));

    sup.stop_service("orphan-svc").await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!is_same_process(&root_id), "Root process must be stopped");
    assert!(
        !is_same_process(&child_id),
        "Orphan descendant sleep process must be terminated"
    );
}

#[tokio::test]
async fn detach_and_reattach_survives_supervisor_restart() {
    let dir = TempDir::new().unwrap();
    let paths = AppPaths::from_override_root(dir.path().to_path_buf());
    let store = Arc::new(ConfigStore::new(paths));
    let redactor = Arc::new(SecretRedactor::new());
    let logs = Arc::new(LogStore::new(500, redactor.clone()));
    let audit = AuditLog::new(None, redactor.clone());
    let (tx1, _rx1) = mpsc::channel(64);
    let sup1 = ProcessSupervisor::new(
        SupervisorConfig::default(),
        logs.clone(),
        redactor.clone(),
        store.clone(),
        audit.clone(),
        tx1,
    );

    let svc = make_shell_service(dir.path(), "detach-svc", "sleep 60");
    let ident = sup1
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
    let detached = sup1.detach_all().await;
    assert_eq!(detached, vec!["detach-svc"]);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(
        is_same_process(&ident),
        "Detached process must stay alive after detach"
    );

    // Simulate brand new DevPanel relaunch.
    let (tx2, _rx2) = mpsc::channel(64);
    let sup2 = ProcessSupervisor::new(
        SupervisorConfig {
            stop_grace_period: Duration::from_millis(600),
            ..Default::default()
        },
        logs,
        redactor,
        store,
        audit,
        tx2,
    );
    let reattached = sup2.reattach_from_leases(&[svc]).await;
    assert_eq!(reattached, vec!["detach-svc"]);
    assert_eq!(
        sup2.status("detach-svc").await.lifecycle,
        ServiceLifecycle::Running
    );

    // Stop cleanly via re-attached supervisor.
    sup2.stop_service("detach-svc").await.unwrap();
    assert!(!is_same_process(&ident));
}

#[tokio::test]
async fn crash_recovery_retries_with_backoff_then_fails() {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(ConfigStore::new(AppPaths::from_override_root(
        dir.path().to_path_buf(),
    )));
    let redactor = Arc::new(SecretRedactor::new());
    let logs = Arc::new(LogStore::new(500, redactor.clone()));
    let audit = AuditLog::new(None, redactor.clone());
    let (tx, _rx) = mpsc::channel(64);
    let sup = ProcessSupervisor::new(
        SupervisorConfig {
            stop_grace_period: Duration::from_millis(500),
            crash_defaults: CrashRecoveryDefaults {
                policy: RestartPolicy::OnFailure,
                max_retries: 2,
                initial_delay_ms: 120,
                multiplier: 1.5,
                max_delay_ms: 500,
                healthy_reset_secs: 60,
            },
        },
        logs.clone(),
        redactor,
        store,
        audit,
        tx,
    );

    let mut svc = make_shell_service(dir.path(), "crash-svc", "echo boom; exit 1");
    svc.restart_policy = Some(RestartPolicy::OnFailure);
    sup.start_service(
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

    tokio::time::sleep(Duration::from_millis(1_800)).await;
    let st = sup.status("crash-svc").await;
    assert_eq!(st.lifecycle, ServiceLifecycle::Failed);
    let boom_count = logs
        .query(&LogQuery {
            service_ids: Some(vec!["crash-svc".into()]),
            stream: Some(devpanel_core::models::LogStream::Stdout),
            search: Some("boom".into()),
            limit: 20,
            ..Default::default()
        })
        .len();
    assert_eq!(
        boom_count, 3,
        "Expected 1 initial run + 2 crash-recovery retries"
    );
}

#[tokio::test]
async fn action_runner_gates_approval_and_redacts_secrets() {
    let dir = TempDir::new().unwrap();
    let redactor = Arc::new(SecretRedactor::new());
    redactor.register_secret("super_action_secret_999");
    let audit = AuditLog::new(None, redactor.clone());
    let (tx, mut rx) = mpsc::channel(64);
    let runner = ActionRunner::new(redactor, audit, tx);

    let mut act = CustomAction {
        id: "act-1".into(),
        name: "Echo".into(),
        description: None,
        command: "/bin/sh".into(),
        args: vec!["-c".into(), "echo token=super_action_secret_999".into()],
        use_shell: false,
        cwd: None,
        stack_filter: Vec::new(),
        env: BTreeMap::new(),
        dangerous: false,
        source: CommandSource::RepoDetected,
        approval: Default::default(),
    };

    // Unapproved repo action must be refused.
    assert!(
        runner
            .run_action(&act, None, dir.path(), &BTreeMap::new())
            .await
            .is_err()
    );

    approve_action(&mut act, dir.path(), Some("Test".into()));
    runner
        .run_action(&act, None, dir.path(), &BTreeMap::new())
        .await
        .unwrap();

    let mut saw_success = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(SupervisorEvent::ActionUpdated(exec))) =
            tokio::time::timeout(Duration::from_millis(200), rx.recv()).await
            && exec.status == ActionStatus::Succeeded
        {
            assert!(
                exec.output_lines
                    .iter()
                    .all(|l| !l.plain.contains("super_action_secret_999"))
            );
            saw_success = true;
            break;
        }
    }
    assert!(saw_success);
}

#[tokio::test]
async fn engine_dependency_failure_blocks_downstream_service() {
    let dir = TempDir::new().unwrap();
    let paths = AppPaths::from_override_root(dir.path().to_path_buf());
    let store = ConfigStore::new(paths.clone());

    let db_svc = ServiceConfig {
        id: "svc-db".into(),
        project_id: "p1".into(),
        name: "DB (Unapproved)".into(),
        stack: None,
        command: "/bin/sh".into(),
        args: vec!["-c".into(), "sleep 5".into()],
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
    let mut api_svc = make_shell_service(dir.path(), "svc-api", "sleep 5");
    api_svc.project_id = "p1".into();
    api_svc.depends_on = vec!["svc-db".into()];

    let mut projects_cfg = devpanel_core::models::ProjectsConfig::default();
    projects_cfg.projects.push(Project {
        id: "p1".into(),
        name: "Demo".into(),
        root_path: dir.path().to_path_buf(),
        group_id: None,
        detected_stacks: Vec::new(),
        services: vec![db_svc, api_svc],
        custom_actions: Vec::new(),
        env_files: Vec::new(),
        runtime: Default::default(),
        notes: None,
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
    });
    store.save_projects(&projects_cfg).unwrap();

    let (handle, mut rx) = spawn_engine(paths).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    handle
        .send(EngineCommand::StartAllProject {
            project_id: "p1".into(),
        })
        .unwrap();

    let mut db_needs_approval = false;
    let mut api_blocked = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(EngineEvent::Snapshot(snap))) =
            tokio::time::timeout(Duration::from_millis(300), rx.recv()).await
        {
            if snap
                .statuses
                .get("svc-db")
                .is_some_and(|s| s.lifecycle == ServiceLifecycle::NeedsApproval)
            {
                db_needs_approval = true;
            }
            if snap
                .statuses
                .get("svc-api")
                .is_some_and(|s| s.lifecycle == ServiceLifecycle::BlockedByDependency)
            {
                api_blocked = true;
            }
            if db_needs_approval && api_blocked {
                break;
            }
        }
    }
    assert!(db_needs_approval, "Prerequisite must be NeedsApproval");
    assert!(
        api_blocked,
        "Downstream service must be BlockedByDependency"
    );
    handle.send(EngineCommand::QuitStopAll).unwrap();
}

#[test]
fn macos_live_env_ipv6_ports_launchd_and_runtimes() {
    // Login shell env captures PATH containing standard macOS developer bins.
    let shell_env = LoginShellEnv::capture(None);
    assert!(shell_env.path.contains("/usr/bin"));

    // IPv6 loopback port detection works natively via libproc.
    if let Ok(v6) = TcpListener::bind("[::1]:0") {
        let port = v6.local_addr().unwrap().port();
        let ports = discover_listening_ports(&[], &BTreeMap::new());
        assert!(
            ports.iter().any(|l| l.port == port),
            "Native port scanner must see IPv6 listener on port {port}"
        );
    }

    // Launchd batch snapshot & RuntimeInventory scan complete cleanly without error.
    let _snap = query_launchctl_snapshot();
    let inv = RuntimeInventory::scan();
    assert!(
        !inv.node.is_empty() || !inv.java.is_empty(),
        "Expected local macOS Node/Java runtimes discovered"
    );
}
