use devpanel_core::config::AppPaths;
use devpanel_core::history::parser::{
    HistorySource, decode_zsh_metafied, parse_bash_history_bytes, parse_zsh_history_bytes,
};
use devpanel_core::history::{
    ConfidenceClass, HistoryScanOptions, analyze_history_entries_in_memory,
    import_discovered_project, scan_selected_folder, scan_shell_history,
};
use devpanel_core::ipc::{
    IpcRequest, harden_socket_permissions, send_ipc_request, validate_ipc_request,
    verify_socket_file_owner,
};
use devpanel_core::lan::{QrMatrix, build_lan_activation_plan};
use devpanel_core::models::{ProjectRuntimeConfig, ReadinessProbe, ServiceConfig, StackKind};
use devpanel_core::runtime::{EngineCommand, EngineEvent, spawn_engine};
use devpanel_core::runtimes::{
    RuntimeInstallation, RuntimeInventory, RuntimeKind, RuntimeManagerKind,
};
use devpanel_core::security::SecretRedactor;
use devpanel_core::system::{
    build_dependency_plan, check_port_availability, detect_docker_status, discover_listening_ports,
    discover_system_services, run_probe_once, transitive_dependents,
};
use std::collections::BTreeMap;
use std::fs;
use std::net::TcpListener;
use std::path::PathBuf;
use std::time::Duration;
use tempfile::TempDir;

#[test]
fn phase2_dag_ordering_cycle_detection_and_failure_propagation() {
    let mut deps = BTreeMap::new();
    deps.insert("db".into(), vec![]);
    deps.insert("cache".into(), vec![]);
    deps.insert("api".into(), vec!["db".into(), "cache".into()]);
    deps.insert("web".into(), vec!["api".into()]);

    let plan = build_dependency_plan(&["web".into()], &deps).unwrap();
    assert_eq!(plan.startup_waves.len(), 3);
    assert_eq!(plan.startup_waves[0], vec!["cache", "db"]);
    assert_eq!(plan.startup_waves[1], vec!["api"]);
    assert_eq!(plan.startup_waves[2], vec!["web"]);
    assert_eq!(plan.shutdown_order.first().map(String::as_str), Some("web"));

    let blocked = transitive_dependents("db", &deps);
    assert!(blocked.contains("api"));
    assert!(blocked.contains("web"));

    let mut cyclic = BTreeMap::new();
    cyclic.insert("a".into(), vec!["b".into()]);
    cyclic.insert("b".into(), vec!["c".into()]);
    cyclic.insert("c".into(), vec!["a".into()]);
    assert!(build_dependency_plan(&["a".into()], &cyclic).is_err());
}

#[tokio::test]
async fn phase2_native_ports_probes_system_services_and_docker() {
    // Bind a real ephemeral localhost TCP listener and confirm our native libproc scanner sees it.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();

    let listeners = discover_listening_ports(&[], &BTreeMap::new());
    let ours = listeners.iter().find(|l| l.port == port);
    assert!(
        ours.is_some(),
        "Native macOS port discovery must detect bound listener on port {port}"
    );
    assert_eq!(ours.unwrap().pid, std::process::id());

    // Port availability check reports busy non-destructively and suggests an alternate free port.
    let avail = check_port_availability(port, &[], &BTreeMap::new());
    assert!(!avail.available);
    assert!(avail.suggested_free_port.is_some());

    // TCP probe succeeds on our real listener and fails cleanly after drop.
    let probe = ReadinessProbe::Tcp {
        host: "127.0.0.1".into(),
        port,
        timeout_ms: 1_000,
        interval_ms: 100,
        max_wait_ms: 1_000,
    };
    assert!(run_probe_once(&probe).await.healthy);
    drop(listener);
    assert!(!run_probe_once(&probe).await.healthy);

    // Built-in system services include MySQL and phpMyAdmin.
    let sys = discover_system_services(&[]);
    assert!(sys.iter().any(|s| s.id == "sys-mysql"));
    assert!(sys.iter().any(|s| s.id == "sys-phpmyadmin"));

    // Docker status detection completes without hanging.
    let docker = detect_docker_status().await;
    assert!(docker.any_daemon_ready || docker.summary_warning.is_some());
}

#[test]
fn phase3_zsh_metafication_bash_multiline_verification_redaction_and_folder_scan() {
    // Opt-in enforcement refuses scanning when consent is false.
    let redactor = SecretRedactor::new();
    let denied = scan_shell_history(&HistoryScanOptions::default(), &redactor);
    assert!(denied.is_err());

    // Metafication decoding test (`0x83` followed by `byte ^ 0x20`).
    // Encoding UTF-8 byte `0xc3` (`é` first byte) -> `0x83, 0xe3`.
    let encoded = vec![b'c', b'd', b' ', 0x83, 0xc3 ^ 0x20, 0x83, 0xa9 ^ 0x20];
    let decoded = decode_zsh_metafied(&encoded);
    assert_eq!(String::from_utf8(decoded).unwrap(), "cd é");

    // Multiline + extended timestamp + secret + destructive command test.
    let dir = TempDir::new().unwrap();
    let verified_dir = dir.path().join("my-next-app");
    fs::create_dir_all(&verified_dir).unwrap();
    fs::write(
        verified_dir.join("package.json"),
        r#"{"name":"my-next-app","scripts":{"dev":"next dev"},"dependencies":{"next":"15"}}"#,
    )
    .unwrap();
    let missing_dir = dir.path().join("ghost-repo");

    let zsh_raw = format!(
        ": 1735450000:0;cd {}\n: 1735450010:0;npm run \\\ndev\n: 1735450020:0;TOKEN=supersecret12345 npm run start\n: 1735450030:0;sudo rm -rf /\n: 1735450040:0;cd {}\n: 1735450050:0;cargo run\n",
        verified_dir.display(),
        missing_dir.display()
    );
    let zsh_entries = parse_zsh_history_bytes(zsh_raw.as_bytes(), HistorySource::Zsh);
    assert!(zsh_entries.iter().any(|e| e.command == "npm run \ndev"));
    assert!(zsh_entries.iter().any(|e| e.timestamp.is_some()));

    let bash_raw = b"#1735450100\ncargo \\\ntest\n";
    let bash_entries = parse_bash_history_bytes(bash_raw);
    assert_eq!(bash_entries.len(), 1);
    assert!(bash_entries[0].command.contains("cargo \ntest"));

    let report = analyze_history_entries_in_memory(
        &zsh_entries,
        dir.path(),
        &[],
        &[],
        vec!["memory-test".into()],
        &redactor,
    );
    assert!(report.blocked_commands_count >= 1);
    assert!(report.redacted_commands_count >= 1);

    let verified = report
        .projects
        .iter()
        .find(|p| p.name == "my-next-app")
        .unwrap();
    assert_eq!(verified.confidence, ConfidenceClass::Verified);
    assert!(verified.suggested_commands.iter().any(|c| c.blocked));
    assert!(
        verified
            .suggested_commands
            .iter()
            .all(|c| !c.redacted_command.contains("supersecret12345"))
    );

    let uncertain = report
        .projects
        .iter()
        .find(|p| p.name == "ghost-repo")
        .unwrap();
    assert_eq!(uncertain.confidence, ConfidenceClass::Uncertain);

    // Importing never approves commands and drops blocked commands.
    let all_ids: Vec<String> = verified
        .suggested_commands
        .iter()
        .map(|c| c.id.clone())
        .collect();
    let imported = import_discovered_project(verified, &all_ids, &[]);
    assert!(imported.services.iter().all(|s| !s.approval.approved));
    assert!(
        imported
            .services
            .iter()
            .all(|s| !s.command.contains("sudo"))
    );

    // User-selected folder scan finds verified project.
    let scanned = scan_selected_folder(dir.path(), 2, &[], &[]);
    assert_eq!(scanned.len(), 1);
    assert_eq!(scanned[0].name, "my-next-app");
}

#[test]
fn phase4_runtimes_and_lan_qr_safety() {
    let inv = RuntimeInventory {
        node: vec![RuntimeInstallation {
            id: "node-nvm-22".into(),
            kind: RuntimeKind::Node,
            version: "22.14.0".into(),
            manager: RuntimeManagerKind::Nvm,
            home_dir: PathBuf::from("/opt/fake/node22"),
            bin_dir: PathBuf::from("/opt/fake/node22/bin"),
            executable: PathBuf::from("/opt/fake/node22/bin/node"),
            label: "Node 22.14.0 (nvm)".into(),
        }],
        java: vec![RuntimeInstallation {
            id: "java-sdkman-21".into(),
            kind: RuntimeKind::Java,
            version: "21.0.5".into(),
            manager: RuntimeManagerKind::Sdkman,
            home_dir: PathBuf::from("/opt/fake/java21"),
            bin_dir: PathBuf::from("/opt/fake/java21/bin"),
            executable: PathBuf::from("/opt/fake/java21/bin/java"),
            label: "Java 21.0.5 (SDKMAN)".into(),
        }],
    };
    let mut base = BTreeMap::new();
    base.insert("PATH".into(), "/usr/bin:/bin".into());
    let overrides = inv.resolve_env_overrides(
        &ProjectRuntimeConfig {
            node_version: Some("22".into()),
            java_version: Some("21".into()),
        },
        &base,
    );
    assert!(
        overrides
            .get("PATH")
            .unwrap()
            .starts_with("/opt/fake/node22/bin:/opt/fake/java21/bin:")
    );
    assert_eq!(overrides.get("JAVA_HOME").unwrap(), "/opt/fake/java21");

    let vite_svc = ServiceConfig {
        id: "svc-vite".into(),
        project_id: "proj-1".into(),
        name: "Vite App".into(),
        stack: Some(StackKind::Vite),
        command: "npm".into(),
        args: vec!["run".into(), "dev".into()],
        use_shell: false,
        cwd: PathBuf::from("/tmp"),
        port: Some(5173),
        url: Some("http://127.0.0.1:5173".into()),
        env: BTreeMap::new(),
        env_file: None,
        depends_on: Vec::new(),
        readiness_probe: None,
        restart_policy: None,
        lan_config: Default::default(),
        source: Default::default(),
        approval: Default::default(),
        auto_open_browser: false,
        color_hint: None,
    };

    // Must refuse when disabled globally or unconfirmed.
    assert!(build_lan_activation_plan(&vite_svc, false, true, Some("192.168.1.42")).is_err());
    assert!(build_lan_activation_plan(&vite_svc, true, false, Some("192.168.1.42")).is_err());

    let plan = build_lan_activation_plan(&vite_svc, true, true, Some("192.168.1.42")).unwrap();
    assert_eq!(plan.lan_url, "http://192.168.1.42:5173");
    assert!(plan.modified_args.contains(&"--".to_string()));
    assert!(plan.modified_args.contains(&"--host".to_string()));
    assert!(plan.modified_args.contains(&"0.0.0.0".to_string()));

    let qr = QrMatrix::generate(&plan.lan_url).unwrap();
    assert!(qr.size >= 21);
    assert!(qr.to_ascii().contains('█'));
}

#[tokio::test]
async fn phase4_engine_uds_ipc_permissions_and_scoping() {
    let dir = TempDir::new().unwrap();
    let paths = AppPaths::from_override_root(dir.path().to_path_buf());
    let (handle, mut rx) = spawn_engine(paths.clone()).unwrap();

    // Wait for initial snapshot and UDS startup.
    let mut ready = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(EngineEvent::Snapshot(snap))) =
            tokio::time::timeout(Duration::from_millis(500), rx.recv()).await
            && snap.uds_listening
        {
            ready = true;
            break;
        }
    }
    assert!(ready, "Engine UDS server should come online");

    // Socket permissions must be 0600 and owner verification must succeed.
    verify_socket_file_owner(&paths.socket_path).unwrap();
    harden_socket_permissions(&paths.socket_path).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&paths.socket_path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    // Typed IPC requests work and reject invalid IDs.
    let projects_resp = send_ipc_request(&paths.socket_path, &IpcRequest::ListProjects)
        .await
        .unwrap();
    assert!(projects_resp.ok);

    let bad_req = IpcRequest::StartService {
        service_id: "../../etc/passwd".into(),
    };
    assert!(validate_ipc_request(&bad_req).is_err());

    let bounded_bad = IpcRequest::ReadLogs {
        service_id: None,
        limit: Some(9_999),
        offset: None,
        stream: None,
        search: None,
    };
    assert!(validate_ipc_request(&bounded_bad).is_err());

    handle.send(EngineCommand::QuitStopAll).unwrap();
    let mut stopped = false;
    let deadline2 = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline2 {
        if let Ok(Some(EngineEvent::ShutdownComplete)) =
            tokio::time::timeout(Duration::from_millis(500), rx.recv()).await
        {
            stopped = true;
            break;
        }
    }
    assert!(stopped);
}
