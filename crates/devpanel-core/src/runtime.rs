use crate::audit::{AuditEvent, AuditLog};
use crate::config::{AppPaths, ConfigBundle, ConfigNotice, ConfigStore};
use crate::detect::{build_project_from_report, detect_project};
use crate::doctor::{
    DoctorReport, FailureDiagnosis, diagnose_failure, format_redacted_diagnostics_report,
    run_doctor,
};
use crate::error::{DevPanelError, Result};
use crate::history::{
    DiscoveredProject, HistoryScanOptions, HistoryScanReport, import_discovered_project,
    scan_selected_folder, scan_shell_history,
};
use crate::ipc::{
    IpcRequest, IpcResponse, LogLineDto, ProjectSummaryDto, ServiceSummaryDto,
    harden_socket_permissions, validate_ipc_request, verify_peer_uid,
};
use crate::lan::{LanActivationPlan, build_lan_activation_plan, detect_lan_ipv4};
use crate::models::{
    ActionExecution, AppConfig, CustomAction, EnvEntryView, LogEntry, ProcessIdentity, Project,
    ProjectGroup, ServiceConfig, ServiceLifecycle, ServiceRuntimeStatus, StackKind, StartProfile,
    SystemServiceDef,
};
use crate::modules::{ModuleRegistry, ModuleSummary, default_registry};
use crate::process::logs::{LogQuery, LogStore};
use crate::process::platform::is_same_process;
use crate::process::{ActionRunner, ProcessSupervisor, SupervisorConfig, SupervisorEvent};
use crate::runtimes::RuntimeInventory;
use crate::security::SecretRedactor;
use crate::security::approval::{approve_action, approve_service, revoke_service_approval};
use crate::security::cmd_safety::{enforce_command_allowed, validate_argv};
use crate::security::env_file::{discover_env_files, load_env_file_views};
use crate::shell_env::LoginShellEnv;
use crate::system::{
    ConflictResolution, DockerStatusReport, PortAvailability, PortListener, SystemServiceStatus,
    build_dependency_plan, build_dynamic_port_plan, check_port_availability, detect_docker_status,
    discover_listening_ports, discover_system_services, find_next_free_port_avoiding,
    inspect_system_service, query_launchctl_snapshot, restart_system_service, rewrite_probe_port,
    run_probe_once, start_system_service, stop_conflicting_owned_process, stop_system_service,
    supports_dynamic_port, transitive_dependents, wait_until_ready,
};
use chrono::Utc;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{Mutex, RwLock, mpsc};
use uuid::Uuid;

/// Commands sent from UI/controllers to the independent background Tokio runtime.
#[derive(Debug)]
pub enum EngineCommand {
    RefreshAll,
    AddProjectFolder {
        path: PathBuf,
    },
    RedetectProject {
        project_id: String,
    },
    RemoveProject {
        project_id: String,
    },
    UpdateProject {
        project: Project,
    },
    AssignProjectGroup {
        project_id: String,
        group_id: Option<String>,
    },
    AddService {
        project_id: String,
        service: ServiceConfig,
    },
    UpdateService {
        service: ServiceConfig,
        approve_now: bool,
    },
    DeleteService {
        project_id: String,
        service_id: String,
    },
    ApproveService {
        service_id: String,
    },
    ApproveAction {
        project_id: String,
        action_id: String,
    },
    SaveCustomAction {
        project_id: String,
        action: CustomAction,
        approve_now: bool,
    },
    StartService {
        service_id: String,
    },
    StopService {
        service_id: String,
    },
    RestartService {
        service_id: String,
    },
    StartAllProject {
        project_id: String,
    },
    StopAllProject {
        project_id: String,
    },
    StartAll,
    StopAll,
    StartProfile {
        profile_id: String,
    },
    SaveGroup {
        group: ProjectGroup,
    },
    DeleteGroup {
        group_id: String,
    },
    SaveProfile {
        profile: StartProfile,
    },
    DeleteProfile {
        profile_id: String,
    },
    RunCustomAction {
        project_id: String,
        action_id: String,
    },
    CancelAction {
        run_id: String,
    },
    LoadEnvViews {
        project_id: String,
    },
    ClearLogs {
        service_id: Option<String>,
    },
    QueryLogs {
        query: LogQuery,
        tag: String,
    },
    RefreshSystemServices,
    StartSystemService {
        id: String,
    },
    StopSystemService {
        id: String,
    },
    RestartSystemService {
        id: String,
    },
    AddUserSystemService {
        def: SystemServiceDef,
    },
    RemoveUserSystemService {
        id: String,
    },
    RefreshPorts,
    CheckPort {
        port: u16,
    },
    ResolvePortConflict {
        resolution: ConflictResolution,
        confirmed: bool,
    },
    RefreshDocker,
    RefreshRuntimesAndEnv,
    ScanHistory {
        include_zsh: bool,
        include_bash: bool,
        include_terminal_sessions: bool,
        explicit_consent: bool,
    },
    ScanFolder {
        root: PathBuf,
    },
    ImportDiscovered {
        project: DiscoveredProject,
        selected_command_ids: Vec<String>,
    },
    EnableLanForService {
        service_id: String,
        confirmed: bool,
    },
    RestoreLocalhostForService {
        service_id: String,
    },
    UpdateAppConfig {
        config: AppConfig,
    },
    RotateMcpToken,
    ReloadConfig,
    RestoreBackup {
        backup_path: PathBuf,
    },
    CompleteOnboarding,
    ReopenOnboarding,
    RunDoctor,
    QuitStopAll,
    QuitDetach,
}

/// Notifications pushed from the background Tokio runtime to the UI over bounded channels.
#[derive(Debug, Clone)]
pub enum EngineEvent {
    Snapshot(Box<EngineSnapshot>),
    LogBatch {
        tag: String,
        entries: Vec<LogEntry>,
    },
    ActionUpdated(ActionExecution),
    EnvLoaded {
        project_id: String,
        entries: Vec<EnvEntryView>,
    },
    PortCheckResult(PortAvailability),
    HistoryReport(HistoryScanReport),
    FolderScanResult(Vec<DiscoveredProject>),
    LanPlanReady(LanActivationPlan),
    Toast {
        message: String,
        is_error: bool,
    },
    ShutdownComplete,
}

/// Immutable UI-facing state snapshot.
#[derive(Debug, Clone)]
pub struct EngineSnapshot {
    pub paths: AppPaths,
    pub config: AppConfig,
    pub projects: Vec<Project>,
    pub groups: Vec<ProjectGroup>,
    pub profiles: Vec<StartProfile>,
    pub statuses: BTreeMap<String, ServiceRuntimeStatus>,
    pub system_services: Vec<SystemServiceStatus>,
    pub ports: Vec<PortListener>,
    pub docker: DockerStatusReport,
    pub runtimes: RuntimeInventory,
    pub shell_env_ok: bool,
    pub shell_name: String,
    pub shell_note: Option<String>,
    pub lan_ip: Option<String>,
    pub modules: Vec<ModuleSummary>,
    pub mcp_token: String,
    pub uds_listening: bool,
    pub audit_events: Vec<AuditEvent>,
    pub config_notices: Vec<ConfigNotice>,
    pub backups: Vec<PathBuf>,
    pub total_log_lines: usize,
    pub doctor: DoctorReport,
    pub diagnostics_text: String,
    pub diagnoses: BTreeMap<String, FailureDiagnosis>,
}

/// Handle owned by the UI thread to drive the independent background Tokio runtime.
#[derive(Clone)]
pub struct EngineHandle {
    cmd_tx: mpsc::Sender<EngineCommand>,
}

impl EngineHandle {
    pub fn send(&self, cmd: EngineCommand) -> Result<()> {
        self.cmd_tx
            .try_send(cmd)
            .map_err(|e| DevPanelError::Process(format!("Engine command queue full/closed: {e}")))
    }

    pub fn try_send(&self, cmd: EngineCommand) -> bool {
        self.cmd_tx.try_send(cmd).is_ok()
    }
}

/// Shared async state inside the dedicated Tokio runtime thread.
struct EngineState {
    store: Arc<ConfigStore>,
    bundle: RwLock<ConfigBundle>,
    redactor: Arc<SecretRedactor>,
    logs: Arc<LogStore>,
    audit: AuditLog,
    supervisor: ProcessSupervisor,
    action_runner: ActionRunner,
    registry: ModuleRegistry,
    shell_env: RwLock<LoginShellEnv>,
    runtimes: RwLock<RuntimeInventory>,
    system_services: RwLock<Vec<SystemServiceStatus>>,
    ports: RwLock<Vec<PortListener>>,
    docker: RwLock<DockerStatusReport>,
    active_lan_urls: RwLock<BTreeMap<String, String>>,
    mcp_token: RwLock<String>,
    uds_listening: RwLock<bool>,
    ui_tx: mpsc::Sender<EngineEvent>,
}

/// Starts the independent background Tokio runtime thread and returns `(EngineHandle, EventReceiver)`.
pub fn spawn_engine(paths: AppPaths) -> Result<(EngineHandle, mpsc::Receiver<EngineEvent>)> {
    paths.ensure_dirs()?;
    let (cmd_tx, cmd_rx) = mpsc::channel::<EngineCommand>(256);
    let (ui_tx, ui_rx) = mpsc::channel::<EngineEvent>(256);

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .thread_name("devpanel-tokio")
        .build()
        .map_err(|e| {
            DevPanelError::Process(format!("Failed to initialize DevPanel Tokio runtime: {e}"))
        })?;

    std::thread::Builder::new()
        .name("devpanel-runtime".into())
        .spawn(move || {
            rt.block_on(async move {
                run_engine_loop(paths, cmd_rx, ui_tx).await;
            });
        })
        .map_err(|e| DevPanelError::Process(format!("Failed to spawn runtime thread: {e}")))?;

    Ok((EngineHandle { cmd_tx }, ui_rx))
}

async fn run_engine_loop(
    paths: AppPaths,
    mut cmd_rx: mpsc::Receiver<EngineCommand>,
    ui_tx: mpsc::Sender<EngineEvent>,
) {
    let store = Arc::new(ConfigStore::new(paths.clone()));
    let bundle = store.load_all().unwrap_or_default();
    let redactor = Arc::new(SecretRedactor::new());
    let logs = Arc::new(LogStore::new(
        bundle.app.general.log_buffer_lines,
        redactor.clone(),
    ));
    let audit = AuditLog::new(Some(paths.audit_log_file.clone()), redactor.clone());
    let (sup_tx, mut sup_rx) = mpsc::channel::<SupervisorEvent>(512);
    let supervisor = ProcessSupervisor::new(
        SupervisorConfig {
            stop_grace_period: Duration::from_millis(bundle.app.general.stop_grace_period_ms),
            crash_defaults: bundle.app.crash_recovery.clone(),
        },
        logs.clone(),
        redactor.clone(),
        store.clone(),
        audit.clone(),
        sup_tx.clone(),
    );
    let action_runner = ActionRunner::new(redactor.clone(), audit.clone(), sup_tx);
    let registry = default_registry().unwrap_or_default();
    let mcp_token = store.load_or_create_mcp_token().unwrap_or_default();
    if !mcp_token.is_empty() {
        redactor.register_secret(mcp_token.clone());
    }

    let shell_env = if bundle.app.general.capture_login_shell_env {
        let pref = bundle.app.general.preferred_shell.clone();
        tokio::task::spawn_blocking(move || LoginShellEnv::capture(pref.as_deref()))
            .await
            .unwrap_or_default()
    } else {
        LoginShellEnv::fallback(
            std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into()),
            "Login-shell capture disabled in settings".into(),
        )
    };
    let runtimes = tokio::task::spawn_blocking(RuntimeInventory::scan)
        .await
        .unwrap_or_default();

    // Seed redactor with all discovered `.env` secret values without displaying them.
    for proj in &bundle.projects.projects {
        for ef in &proj.env_files {
            if let Ok(views) = load_env_file_views(ef) {
                for v in views {
                    if v.is_secret {
                        redactor.register_secret(v.raw_value);
                    }
                }
            }
        }
    }

    let initial_docker = detect_docker_status().await;

    let state = Arc::new(EngineState {
        store,
        bundle: RwLock::new(bundle),
        redactor,
        logs,
        audit,
        supervisor,
        action_runner,
        registry,
        shell_env: RwLock::new(shell_env),
        runtimes: RwLock::new(runtimes),
        system_services: RwLock::new(Vec::new()),
        ports: RwLock::new(Vec::new()),
        docker: RwLock::new(initial_docker),
        active_lan_urls: RwLock::new(BTreeMap::new()),
        mcp_token: RwLock::new(mcp_token),
        uds_listening: RwLock::new(false),
        ui_tx,
    });

    // Re-attach verified processes from `state.json` leases.
    {
        let all_svcs = collect_all_services(&state).await;
        let reattached = state.supervisor.reattach_from_leases(&all_svcs).await;
        if !reattached.is_empty() {
            state.audit.record(
                "lifecycle",
                "reattach_summary",
                format!("Re-attached {} service(s)", reattached.len()),
                true,
            );
        }
    }

    // Start local UDS IPC server if enabled.
    let uds_shutdown = {
        let enabled = state.bundle.read().await.app.mcp.uds_enabled;
        if enabled {
            start_uds_server(state.clone()).await
        } else {
            None
        }
    };

    // Initial background scan of system services and ports.
    refresh_system_services(&state).await;
    refresh_ports(&state).await;
    push_snapshot(&state).await;

    // Periodic metrics + light status refresh ticker.
    let mut metrics_tick = tokio::time::interval(Duration::from_secs(2));
    metrics_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut sys_tick = tokio::time::interval(Duration::from_secs(10));
    sys_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            maybe_cmd = cmd_rx.recv() => {
                let Some(cmd) = maybe_cmd else {
                    break;
                };
                match cmd {
                    EngineCommand::QuitStopAll => {
                        state.supervisor.stop_all().await;
                        state.active_lan_urls.write().await.clear();
                        state.registry.shutdown_all();
                        if let Some(cancel) = uds_shutdown {
                            let _ = cancel.send(());
                        }
                        let _ = std::fs::remove_file(&state.store.paths.socket_path);
                        let _ = state.ui_tx.send(EngineEvent::ShutdownComplete).await;
                        break;
                    }
                    EngineCommand::QuitDetach => {
                        let _ = state.supervisor.detach_all().await;
                        state.registry.shutdown_all();
                        if let Some(cancel) = uds_shutdown {
                            let _ = cancel.send(());
                        }
                        let _ = std::fs::remove_file(&state.store.paths.socket_path);
                        let _ = state.ui_tx.send(EngineEvent::ShutdownComplete).await;
                        break;
                    }
                    other => {
                        handle_command(&state, other).await;
                    }
                }
            }
            maybe_sup = sup_rx.recv() => {
                if let Some(evt) = maybe_sup {
                    match evt {
                        SupervisorEvent::StatusChanged(_) => {
                            push_snapshot(&state).await;
                        }
                        SupervisorEvent::LogLine { .. } => {
                            // UI polls/receives bounded snapshots and logs smoothly.
                        }
                        SupervisorEvent::ActionUpdated(exec) => {
                            let _ = state.ui_tx.try_send(EngineEvent::ActionUpdated(exec));
                        }
                        SupervisorEvent::LanRestoreNeeded { service_id, original_bind_host } => {
                            state.active_lan_urls.write().await.remove(&service_id);
                            let restore_note = original_bind_host.unwrap_or_else(|| "127.0.0.1".into());
                            state.audit.record(
                                "lan",
                                "auto_restore",
                                format!("Restored localhost policy ({restore_note}) for {service_id}"),
                                true,
                            );
                            send_toast(&state, format!("LAN exposure automatically restored to localhost ({restore_note})."), false).await;
                            push_snapshot(&state).await;
                        }
                    }
                }
            }
            _ = metrics_tick.tick() => {
                let updates = state.supervisor.sample_metrics().await;
                if !updates.is_empty() {
                    push_snapshot(&state).await;
                }
            }
            _ = sys_tick.tick() => {
                refresh_system_services(&state).await;
                push_snapshot(&state).await;
            }
        }
    }
}

async fn handle_command(state: &Arc<EngineState>, cmd: EngineCommand) {
    match cmd {
        EngineCommand::RefreshAll => {
            refresh_system_services(state).await;
            refresh_ports(state).await;
            let docker = detect_docker_status().await;
            *state.docker.write().await = docker;
            push_snapshot(state).await;
        }
        EngineCommand::RedetectProject { project_id } => {
            let Some(existing) = state
                .bundle
                .read()
                .await
                .projects
                .projects
                .iter()
                .find(|p| p.id == project_id)
                .cloned()
            else {
                send_toast(state, "Project not found.".into(), true).await;
                return;
            };
            let (detectors, actions) = {
                let b = state.bundle.read().await;
                let mut dets = b.detectors.detectors.clone();
                dets.extend(state.registry.contributed_detectors());
                let mut acts = b.actions.actions.clone();
                acts.extend(state.registry.contributed_actions());
                (dets, acts)
            };
            let path_clone = existing.root_path.clone();
            let pid_clone = project_id.clone();
            let Ok(rep) = tokio::task::spawn_blocking(move || {
                detect_project(&path_clone, &pid_clone, &detectors, &actions)
            })
            .await
            else {
                send_toast(state, "Stack re-detection task failed.".into(), true).await;
                return;
            };

            let mut added_actions = 0usize;
            let mut updated_services = 0usize;
            let mut b = state.bundle.write().await;
            if let Some(proj) = b.projects.projects.iter_mut().find(|p| p.id == project_id) {
                proj.detected_stacks = rep.stacks;
                for ef in rep.env_files {
                    if !proj.env_files.contains(&ef) {
                        if let Ok(entries) = load_env_file_views(&ef) {
                            for entry in entries {
                                if entry.is_secret {
                                    state.redactor.register_secret(entry.raw_value);
                                }
                            }
                        }
                        proj.env_files.push(ef);
                    }
                }
                for det_svc in rep.services {
                    if let Some(cur) = proj.services.iter_mut().find(|s| {
                        s.cwd == det_svc.cwd
                            && s.command == det_svc.command
                            && s.args == det_svc.args
                    }) {
                        let mut touched = false;
                        if let Some(ref det_stack) = det_svc.stack
                            && crate::stack_workbench::is_stack_upgrade(
                                cur.stack.as_ref(),
                                det_stack,
                            )
                        {
                            cur.stack = Some(det_stack.clone());
                            touched = true;
                        }
                        if cur.port.is_none() && det_svc.port.is_some() {
                            cur.port = det_svc.port;
                            touched = true;
                        }
                        if cur.url.is_none() && det_svc.url.is_some() {
                            cur.url = det_svc.url.clone();
                            touched = true;
                        }
                        if touched {
                            updated_services += 1;
                        }
                    } else if !proj.services.iter().any(|s| s.name == det_svc.name) {
                        proj.services.push(det_svc);
                        updated_services += 1;
                    }
                }
                for det_act in rep.actions {
                    let exists = proj.custom_actions.iter().any(|a| {
                        a.name.eq_ignore_ascii_case(&det_act.name)
                            || (a.command == det_act.command && a.args == det_act.args)
                    });
                    if !exists {
                        proj.custom_actions.push(det_act);
                        added_actions += 1;
                    }
                }
                proj.updated_at = chrono::Utc::now();
                let _ = state.store.save_projects(&b.projects);
            }
            drop(b);
            send_toast(
                state,
                format!(
                    "Re-detected stack: updated {updated_services} service(s), added {added_actions} action(s) (review & approve before running)."
                ),
                false,
            )
            .await;
            push_snapshot(state).await;
        }
        EngineCommand::AddProjectFolder { path } => {
            let (detectors, actions) = {
                let b = state.bundle.read().await;
                let mut dets = b.detectors.detectors.clone();
                dets.extend(state.registry.contributed_detectors());
                let mut acts = b.actions.actions.clone();
                acts.extend(state.registry.contributed_actions());
                (dets, acts)
            };
            let project_id = format!("proj-{}", Uuid::new_v4().simple());
            let path_clone = path.clone();
            let pid_clone = project_id.clone();
            let report = tokio::task::spawn_blocking(move || {
                detect_project(&path_clone, &pid_clone, &detectors, &actions)
            })
            .await;

            match report {
                Ok(rep) => {
                    let mut project = build_project_from_report(rep, project_id);
                    project.runtime = RuntimeInventory::detect_project_hints(&project.root_path);
                    for ef in &project.env_files {
                        if let Ok(views) = load_env_file_views(ef) {
                            for v in views {
                                if v.is_secret {
                                    state.redactor.register_secret(v.raw_value);
                                }
                            }
                        }
                    }
                    let name = project.name.clone();
                    let svc_count = project.services.len();
                    let mut b = state.bundle.write().await;
                    let already = b
                        .projects
                        .projects
                        .iter()
                        .any(|p| p.root_path == project.root_path);
                    if already {
                        drop(b);
                        send_toast(
                            state,
                            format!("Project '{name}' is already registered."),
                            true,
                        )
                        .await;
                    } else {
                        b.projects.projects.push(project);
                        if let Err(e) = state.store.save_projects(&b.projects) {
                            drop(b);
                            send_toast(state, format!("Failed saving project: {e}"), true).await;
                        } else {
                            drop(b);
                            state.audit.record(
                                "project",
                                "add",
                                format!("{name} ({svc_count} services)"),
                                true,
                            );
                            send_toast(state, format!("Added '{name}' with {svc_count} detected service(s) awaiting approval."), false).await;
                        }
                    }
                }
                Err(e) => send_toast(state, format!("Detection failed: {e}"), true).await,
            }
            push_snapshot(state).await;
        }
        EngineCommand::RemoveProject { project_id } => {
            let service_ids: Vec<String> = {
                let b = state.bundle.read().await;
                b.projects
                    .projects
                    .iter()
                    .find(|p| p.id == project_id)
                    .map(|p| p.services.iter().map(|s| s.id.clone()).collect())
                    .unwrap_or_default()
            };
            for sid in &service_ids {
                let _ = state.supervisor.stop_service(sid).await;
                state.active_lan_urls.write().await.remove(sid);
            }
            let mut b = state.bundle.write().await;
            b.projects.projects.retain(|p| p.id != project_id);
            let _ = state.store.save_projects(&b.projects);
            drop(b);
            state.audit.record("project", "remove", &project_id, true);
            send_toast(state, "Project removed.".into(), false).await;
            push_snapshot(state).await;
        }
        EngineCommand::UpdateProject { mut project } => {
            project.updated_at = Utc::now();
            let mut b = state.bundle.write().await;
            if let Some(slot) = b.projects.projects.iter_mut().find(|p| p.id == project.id) {
                *slot = project;
                if let Err(e) = state.store.save_projects(&b.projects) {
                    drop(b);
                    send_toast(state, format!("Failed saving project: {e}"), true).await;
                } else {
                    drop(b);
                    send_toast(state, "Project settings saved.".into(), false).await;
                }
            }
            push_snapshot(state).await;
        }
        EngineCommand::AssignProjectGroup {
            project_id,
            group_id,
        } => {
            let mut b = state.bundle.write().await;
            if let Some(p) = b.projects.projects.iter_mut().find(|p| p.id == project_id) {
                p.group_id = group_id;
                p.updated_at = Utc::now();
                let _ = state.store.save_projects(&b.projects);
            }
            drop(b);
            push_snapshot(state).await;
        }
        EngineCommand::AddService {
            project_id,
            service,
        } => {
            if let Err(e) = validate_argv(&service.command, &service.args) {
                send_toast(state, e.to_string(), true).await;
                return;
            }
            if let Err(e) = enforce_command_allowed(&service.display_command()) {
                send_toast(state, e.to_string(), true).await;
                return;
            }
            let mut b = state.bundle.write().await;
            if let Some(p) = b.projects.projects.iter_mut().find(|p| p.id == project_id) {
                p.services.push(service);
                p.updated_at = Utc::now();
                if let Err(e) = state.store.save_projects(&b.projects) {
                    drop(b);
                    send_toast(state, format!("Failed saving service: {e}"), true).await;
                    return;
                }
            }
            drop(b);
            send_toast(state, "Service added.".into(), false).await;
            push_snapshot(state).await;
        }
        EngineCommand::UpdateService {
            mut service,
            approve_now,
        } => {
            if let Err(e) = validate_argv(&service.command, &service.args) {
                send_toast(state, e.to_string(), true).await;
                return;
            }
            if let Err(e) = enforce_command_allowed(&service.display_command()) {
                send_toast(state, e.to_string(), true).await;
                return;
            }
            state.supervisor.cancel_pending_restart(&service.id).await;
            if approve_now {
                approve_service(&mut service, Some("Approved while saving edits".into()));
            } else {
                // Any edit invalidates previous fingerprint approval unless explicitly re-approved.
                revoke_service_approval(&mut service);
            }
            let mut b = state.bundle.write().await;
            for p in &mut b.projects.projects {
                if let Some(slot) = p.services.iter_mut().find(|s| s.id == service.id) {
                    *slot = service;
                    p.updated_at = Utc::now();
                    break;
                }
            }
            if let Err(e) = state.store.save_projects(&b.projects) {
                drop(b);
                send_toast(state, format!("Failed saving service: {e}"), true).await;
                return;
            }
            drop(b);
            send_toast(state, "Service configuration updated.".into(), false).await;
            push_snapshot(state).await;
        }
        EngineCommand::DeleteService {
            project_id,
            service_id,
        } => {
            let _ = state.supervisor.stop_service(&service_id).await;
            state.active_lan_urls.write().await.remove(&service_id);
            let mut b = state.bundle.write().await;
            if let Some(p) = b.projects.projects.iter_mut().find(|p| p.id == project_id) {
                p.services.retain(|s| s.id != service_id);
                p.updated_at = Utc::now();
                let _ = state.store.save_projects(&b.projects);
            }
            drop(b);
            push_snapshot(state).await;
        }
        EngineCommand::ApproveService { service_id } => {
            let mut approved_name = None;
            let mut b = state.bundle.write().await;
            for p in &mut b.projects.projects {
                if let Some(svc) = p.services.iter_mut().find(|s| s.id == service_id) {
                    if let Err(e) = enforce_command_allowed(&svc.display_command()) {
                        drop(b);
                        send_toast(state, e.to_string(), true).await;
                        return;
                    }
                    approve_service(svc, Some("Explicitly approved by user".into()));
                    approved_name = Some(svc.name.clone());
                    break;
                }
            }
            if let Some(name) = approved_name {
                let _ = state.store.save_projects(&b.projects);
                drop(b);
                state
                    .audit
                    .record("security", "approve_service", &name, true);
                send_toast(state, format!("Approved '{name}'."), false).await;
            }
            push_snapshot(state).await;
        }
        EngineCommand::ApproveAction {
            project_id,
            action_id,
        } => {
            let mut b = state.bundle.write().await;
            if let Some(p) = b.projects.projects.iter_mut().find(|p| p.id == project_id) {
                let root = p.root_path.clone();
                if let Some(act) = p.custom_actions.iter_mut().find(|a| a.id == action_id) {
                    let cwd = act.cwd.clone().unwrap_or(root);
                    approve_action(act, &cwd, Some("Explicitly approved by user".into()));
                    let name = act.name.clone();
                    let _ = state.store.save_projects(&b.projects);
                    drop(b);
                    state
                        .audit
                        .record("security", "approve_action", &name, true);
                    send_toast(state, format!("Approved action '{name}'."), false).await;
                }
            }
            push_snapshot(state).await;
        }
        EngineCommand::SaveCustomAction {
            project_id,
            mut action,
            approve_now,
        } => {
            if let Err(e) = validate_argv(&action.command, &action.args) {
                send_toast(state, e.to_string(), true).await;
                return;
            }
            let cmd_line = if action.args.is_empty() {
                action.command.clone()
            } else {
                format!("{} {}", action.command, action.args.join(" "))
            };
            if let Err(e) = enforce_command_allowed(&cmd_line) {
                send_toast(state, e.to_string(), true).await;
                return;
            }
            let mut b = state.bundle.write().await;
            if let Some(p) = b.projects.projects.iter_mut().find(|p| p.id == project_id) {
                let cwd = action.cwd.clone().unwrap_or_else(|| p.root_path.clone());
                if approve_now {
                    approve_action(&mut action, &cwd, Some("Approved on save".into()));
                } else {
                    action.approval.approved = false;
                    action.approval.approved_fingerprint = None;
                    action.approval.approved_at = None;
                }
                if let Some(slot) = p.custom_actions.iter_mut().find(|a| a.id == action.id) {
                    *slot = action;
                } else {
                    p.custom_actions.push(action);
                }
                p.updated_at = Utc::now();
                let _ = state.store.save_projects(&b.projects);
            }
            drop(b);
            send_toast(state, "Custom action saved.".into(), false).await;
            push_snapshot(state).await;
        }
        EngineCommand::StartService { service_id } => {
            if let Err(e) = start_service_with_deps(state, &service_id).await {
                send_toast(state, e.to_string(), true).await;
            }
            refresh_ports(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::StopService { service_id } => {
            if let Err(e) = state.supervisor.stop_service(&service_id).await {
                send_toast(state, e.to_string(), true).await;
            }
            refresh_ports(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::RestartService { service_id } => {
            if let Some((svc, _)) = find_service_and_runtime(state, &service_id).await
                && let Err(e) = crate::security::approval::ensure_service_approved(&svc)
            {
                send_toast(state, e.to_string(), true).await;
                return;
            }
            let _ = state.supervisor.stop_service(&service_id).await;
            if let Err(e) = start_service_with_deps(state, &service_id).await {
                send_toast(state, e.to_string(), true).await;
            }
            refresh_ports(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::StartAllProject { project_id } => {
            let ids: Vec<String> = state
                .bundle
                .read()
                .await
                .projects
                .projects
                .iter()
                .find(|p| p.id == project_id)
                .map(|p| p.services.iter().map(|s| s.id.clone()).collect())
                .unwrap_or_default();
            if let Err(e) = start_services_ordered(state, &ids).await {
                send_toast(state, e.to_string(), true).await;
            }
            refresh_ports(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::StopAllProject { project_id } => {
            let ids: Vec<String> = state
                .bundle
                .read()
                .await
                .projects
                .projects
                .iter()
                .find(|p| p.id == project_id)
                .map(|p| p.services.iter().map(|s| s.id.clone()).collect())
                .unwrap_or_default();
            for id in ids {
                let _ = state.supervisor.stop_service(&id).await;
            }
            refresh_ports(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::StartAll => {
            let ids: Vec<String> = collect_all_services(state)
                .await
                .into_iter()
                .map(|s| s.id)
                .collect();
            if let Err(e) = start_services_ordered(state, &ids).await {
                send_toast(state, e.to_string(), true).await;
            }
            refresh_ports(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::StopAll => {
            state.supervisor.stop_all().await;
            refresh_ports(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::StartProfile { profile_id } => {
            let (profile, all_svcs) = {
                let b = state.bundle.read().await;
                let prof = b
                    .profiles
                    .profiles
                    .iter()
                    .find(|p| p.id == profile_id)
                    .cloned();
                let svcs: Vec<ServiceConfig> = b
                    .projects
                    .projects
                    .iter()
                    .flat_map(|p| p.services.clone())
                    .collect();
                (prof, svcs)
            };
            let Some(prof) = profile else {
                send_toast(state, "Profile not found.".into(), true).await;
                return;
            };
            // Start referenced system services first.
            let sys_defs = current_system_service_defs(state).await;
            for sid in &prof.system_service_ids {
                if let Some(def) = sys_defs.iter().find(|d| &d.id == sid) {
                    let def_c = def.clone();
                    let _ = tokio::task::spawn_blocking(move || start_system_service(&def_c)).await;
                }
            }
            // If template profile has no explicit IDs, match smartly by stack.
            let targets = if !prof.service_ids.is_empty() {
                prof.service_ids.clone()
            } else if prof.name.to_lowercase().contains("backend") {
                all_svcs
                    .iter()
                    .filter(|s| !matches!(s.stack, Some(StackKind::NextJs | StackKind::Vite)))
                    .map(|s| s.id.clone())
                    .collect()
            } else {
                all_svcs.iter().map(|s| s.id.clone()).collect()
            };
            if let Err(e) = start_services_ordered(state, &targets).await {
                send_toast(state, e.to_string(), true).await;
            }
            send_toast(state, format!("Launched profile '{}'.", prof.name), false).await;
            refresh_ports(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::SaveGroup { group } => {
            let mut b = state.bundle.write().await;
            if let Some(slot) = b.profiles.groups.iter_mut().find(|g| g.id == group.id) {
                *slot = group;
            } else {
                b.profiles.groups.push(group);
            }
            let _ = state.store.save_profiles(&b.profiles);
            drop(b);
            push_snapshot(state).await;
        }
        EngineCommand::DeleteGroup { group_id } => {
            let mut b = state.bundle.write().await;
            b.profiles.groups.retain(|g| g.id != group_id);
            for p in &mut b.projects.projects {
                if p.group_id.as_deref() == Some(group_id.as_str()) {
                    p.group_id = None;
                }
            }
            let _ = state.store.save_profiles(&b.profiles);
            let _ = state.store.save_projects(&b.projects);
            drop(b);
            push_snapshot(state).await;
        }
        EngineCommand::SaveProfile { profile } => {
            let mut b = state.bundle.write().await;
            if let Some(slot) = b.profiles.profiles.iter_mut().find(|p| p.id == profile.id) {
                *slot = profile;
            } else {
                b.profiles.profiles.push(profile);
            }
            let _ = state.store.save_profiles(&b.profiles);
            drop(b);
            push_snapshot(state).await;
        }
        EngineCommand::DeleteProfile { profile_id } => {
            let mut b = state.bundle.write().await;
            b.profiles.profiles.retain(|p| p.id != profile_id);
            let _ = state.store.save_profiles(&b.profiles);
            drop(b);
            push_snapshot(state).await;
        }
        EngineCommand::RunCustomAction {
            project_id,
            action_id,
        } => {
            let found = {
                let b = state.bundle.read().await;
                b.projects
                    .projects
                    .iter()
                    .find(|p| p.id == project_id)
                    .and_then(|p| {
                        p.custom_actions
                            .iter()
                            .find(|a| a.id == action_id)
                            .map(|a| (a.clone(), p.root_path.clone(), p.runtime.clone()))
                    })
            };
            let Some((action, root, rt_cfg)) = found else {
                send_toast(state, "Action not found.".into(), true).await;
                return;
            };
            let cwd = action.cwd.clone().unwrap_or(root);
            let base = build_project_env(state, &rt_cfg).await;
            if let Err(e) = state
                .action_runner
                .run_action(&action, Some(project_id), &cwd, &base)
                .await
            {
                send_toast(state, e.to_string(), true).await;
            }
        }
        EngineCommand::CancelAction { run_id } => {
            let _ = state.action_runner.cancel(&run_id).await;
        }
        EngineCommand::LoadEnvViews { project_id } => {
            let root_and_files = {
                let b = state.bundle.read().await;
                b.projects
                    .projects
                    .iter()
                    .find(|p| p.id == project_id)
                    .map(|p| {
                        let mut files = p.env_files.clone();
                        for discovered in discover_env_files(&p.root_path) {
                            if !files.contains(&discovered) {
                                files.push(discovered);
                            }
                        }
                        files
                    })
                    .unwrap_or_default()
            };
            let mut entries = Vec::new();
            for f in root_and_files {
                if let Ok(views) = load_env_file_views(&f) {
                    for v in &views {
                        if v.is_secret {
                            state.redactor.register_secret(v.raw_value.clone());
                        }
                    }
                    entries.extend(views);
                }
            }
            let _ = state.ui_tx.try_send(EngineEvent::EnvLoaded {
                project_id,
                entries,
            });
        }
        EngineCommand::ClearLogs { service_id } => {
            if let Some(id) = service_id {
                state.logs.clear_service(&id);
            } else {
                state.logs.clear_all();
            }
            push_snapshot(state).await;
        }
        EngineCommand::QueryLogs { query, tag } => {
            let entries = state.logs.query(&query);
            let _ = state.ui_tx.try_send(EngineEvent::LogBatch { tag, entries });
        }
        EngineCommand::RefreshSystemServices => {
            refresh_system_services(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::StartSystemService { id } => {
            let defs = current_system_service_defs(state).await;
            if let Some(def) = defs.iter().find(|d| d.id == id) {
                let def_c = def.clone();
                let res = tokio::task::spawn_blocking(move || start_system_service(&def_c)).await;
                match res {
                    Ok(Ok(msg)) => send_toast(state, msg, false).await,
                    Ok(Err(e)) => send_toast(state, e.to_string(), true).await,
                    Err(e) => send_toast(state, e.to_string(), true).await,
                }
            }
            refresh_system_services(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::StopSystemService { id } => {
            let defs = current_system_service_defs(state).await;
            if let Some(def) = defs.iter().find(|d| d.id == id) {
                let def_c = def.clone();
                let res = tokio::task::spawn_blocking(move || stop_system_service(&def_c)).await;
                match res {
                    Ok(Ok(msg)) => send_toast(state, msg, false).await,
                    Ok(Err(e)) => send_toast(state, e.to_string(), true).await,
                    Err(e) => send_toast(state, e.to_string(), true).await,
                }
            }
            refresh_system_services(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::RestartSystemService { id } => {
            let defs = current_system_service_defs(state).await;
            if let Some(def) = defs.iter().find(|d| d.id == id) {
                let def_c = def.clone();
                let res = tokio::task::spawn_blocking(move || restart_system_service(&def_c)).await;
                match res {
                    Ok(Ok(msg)) => send_toast(state, msg, false).await,
                    Ok(Err(e)) => send_toast(state, e.to_string(), true).await,
                    Err(e) => send_toast(state, e.to_string(), true).await,
                }
            }
            refresh_system_services(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::AddUserSystemService { def } => {
            let mut b = state.bundle.write().await;
            b.system_services.services.retain(|s| s.id != def.id);
            b.system_services.services.push(def);
            let _ = state.store.save_system_services(&b.system_services);
            drop(b);
            refresh_system_services(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::RemoveUserSystemService { id } => {
            let mut b = state.bundle.write().await;
            b.system_services.services.retain(|s| s.id != id);
            let _ = state.store.save_system_services(&b.system_services);
            drop(b);
            refresh_system_services(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::RefreshPorts => {
            refresh_ports(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::CheckPort { port } => {
            let svcs = collect_all_services(state).await;
            let pids = collect_managed_pids(state).await;
            let res =
                tokio::task::spawn_blocking(move || check_port_availability(port, &svcs, &pids))
                    .await;
            if let Ok(avail) = res {
                let _ = state.ui_tx.try_send(EngineEvent::PortCheckResult(avail));
            }
        }
        EngineCommand::ResolvePortConflict {
            resolution,
            confirmed,
        } => {
            if !confirmed {
                send_toast(
                    state,
                    "Conflict resolution requires explicit confirmation.".into(),
                    true,
                )
                .await;
                return;
            }
            match resolution {
                ConflictResolution::SwitchPort {
                    service_id,
                    new_port,
                } => {
                    let mut b = state.bundle.write().await;
                    for p in &mut b.projects.projects {
                        if let Some(svc) = p.services.iter_mut().find(|s| s.id == service_id) {
                            svc.port = Some(new_port);
                            svc.url = Some(format!("http://127.0.0.1:{new_port}"));
                            break;
                        }
                    }
                    let _ = state.store.save_projects(&b.projects);
                    drop(b);
                    send_toast(
                        state,
                        format!("Switched service port to {new_port}."),
                        false,
                    )
                    .await;
                }
                ConflictResolution::StopOwnedProcess { identity, port } => {
                    match stop_conflicting_owned_process(&identity) {
                        Ok(()) => {
                            state.audit.record(
                                "ports",
                                "stop_conflict_pid",
                                format!("pid={} port={port}", identity.pid),
                                true,
                            );
                            send_toast(
                                state,
                                format!(
                                    "Sent SIGTERM to user-owned process {} on port {port}.",
                                    identity.pid
                                ),
                                false,
                            )
                            .await;
                        }
                        Err(e) => {
                            send_toast(state, e.to_string(), true).await;
                        }
                    }
                }
            }
            refresh_ports(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::RefreshDocker => {
            let docker = detect_docker_status().await;
            *state.docker.write().await = docker;
            push_snapshot(state).await;
        }
        EngineCommand::RefreshRuntimesAndEnv => {
            let pref = state
                .bundle
                .read()
                .await
                .app
                .general
                .preferred_shell
                .clone();
            let (env, rt) = tokio::task::spawn_blocking(move || {
                (
                    LoginShellEnv::capture(pref.as_deref()),
                    RuntimeInventory::scan(),
                )
            })
            .await
            .unwrap_or_default();
            *state.shell_env.write().await = env;
            *state.runtimes.write().await = rt;
            send_toast(
                state,
                "Refreshed login-shell environment and runtimes.".into(),
                false,
            )
            .await;
            push_snapshot(state).await;
        }
        EngineCommand::ScanHistory {
            include_zsh,
            include_bash,
            include_terminal_sessions,
            explicit_consent,
        } => {
            let (detectors, existing_roots) = {
                let mut b = state.bundle.write().await;
                b.app.history.opted_in = explicit_consent;
                b.app.history.include_zsh = include_zsh;
                b.app.history.include_bash = include_bash;
                b.app.history.include_terminal_sessions = include_terminal_sessions;
                let _ = state.store.save_app(&b.app);
                let mut dets = b.detectors.detectors.clone();
                dets.extend(state.registry.contributed_detectors());
                let roots: Vec<PathBuf> = b
                    .projects
                    .projects
                    .iter()
                    .map(|p| p.root_path.clone())
                    .collect();
                (dets, roots)
            };
            let opts = HistoryScanOptions {
                explicit_consent,
                include_zsh,
                include_bash,
                include_terminal_sessions,
                custom_detectors: detectors,
                existing_project_roots: existing_roots,
                ..Default::default()
            };
            let redactor = state.redactor.clone();
            let res =
                tokio::task::spawn_blocking(move || scan_shell_history(&opts, &redactor)).await;
            match res {
                Ok(Ok(report)) => {
                    state.audit.record(
                        "history",
                        "scan",
                        format!(
                            "{} candidates ({} blocked, {} redacted)",
                            report.projects.len(),
                            report.blocked_commands_count,
                            report.redacted_commands_count
                        ),
                        true,
                    );
                    let _ = state.ui_tx.try_send(EngineEvent::HistoryReport(report));
                }
                Ok(Err(e)) => send_toast(state, e.to_string(), true).await,
                Err(e) => send_toast(state, e.to_string(), true).await,
            }
            push_snapshot(state).await;
        }
        EngineCommand::ScanFolder { root } => {
            let (detectors, existing_roots) = {
                let b = state.bundle.read().await;
                let mut dets = b.detectors.detectors.clone();
                dets.extend(state.registry.contributed_detectors());
                let roots: Vec<PathBuf> = b
                    .projects
                    .projects
                    .iter()
                    .map(|p| p.root_path.clone())
                    .collect();
                (dets, roots)
            };
            let found = tokio::task::spawn_blocking(move || {
                scan_selected_folder(&root, 3, &existing_roots, &detectors)
            })
            .await
            .unwrap_or_default();
            let _ = state.ui_tx.try_send(EngineEvent::FolderScanResult(found));
        }
        EngineCommand::ImportDiscovered {
            project,
            selected_command_ids,
        } => {
            let detectors = {
                let b = state.bundle.read().await;
                let mut dets = b.detectors.detectors.clone();
                dets.extend(state.registry.contributed_detectors());
                dets
            };
            let imported = import_discovered_project(&project, &selected_command_ids, &detectors);
            // Register discovered `.env` secrets with the redactor immediately.
            for ef in &imported.env_files {
                if let Ok(entries) = load_env_file_views(ef) {
                    for entry in entries {
                        if entry.is_secret {
                            state.redactor.register_secret(entry.raw_value);
                        }
                    }
                }
            }
            let name = imported.name.clone();
            let mut b = state.bundle.write().await;
            if !b
                .projects
                .projects
                .iter()
                .any(|p| p.root_path == imported.root_path)
            {
                b.projects.projects.push(imported);
                let _ = state.store.save_projects(&b.projects);
                drop(b);
                state.audit.record("history", "import_project", &name, true);
                send_toast(
                    state,
                    format!("Imported '{name}' for review (commands start unapproved)."),
                    false,
                )
                .await;
            } else {
                drop(b);
                send_toast(
                    state,
                    format!("'{name}' is already in your workspace."),
                    true,
                )
                .await;
            }
            push_snapshot(state).await;
        }
        EngineCommand::EnableLanForService {
            service_id,
            confirmed,
        } => {
            let Some((svc, rt_cfg)) = find_service_and_runtime(state, &service_id).await else {
                send_toast(state, "Service not found.".into(), true).await;
                return;
            };
            // Verify approval BEFORE mutating LAN settings or stopping the running service.
            if let Err(e) = crate::security::approval::ensure_service_approved(&svc) {
                send_toast(state, e.to_string(), true).await;
                return;
            }
            if !confirmed {
                send_toast(
                    state,
                    "Explicit confirmation is required before exposing a service to LAN.".into(),
                    true,
                )
                .await;
                return;
            }
            let current_status = state.supervisor.status(&service_id).await;
            let mut lan_target_svc = svc.clone();
            if let Some(active_port) = current_status.active_port
                && svc.port != Some(active_port)
            {
                let dplan = build_dynamic_port_plan(&svc, active_port);
                lan_target_svc.port = Some(active_port);
                lan_target_svc.args = dplan.modified_args;
                lan_target_svc.env.extend(dplan.extra_env);
            }
            // Validate LAN plan BEFORE persisting `lan.enabled = true`.
            let plan = match build_lan_activation_plan(&lan_target_svc, true, confirmed, None) {
                Ok(p) => p,
                Err(e) => {
                    send_toast(state, e.to_string(), true).await;
                    return;
                }
            };
            {
                let mut b = state.bundle.write().await;
                if !b.app.lan.enabled {
                    b.app.lan.enabled = true;
                    let _ = state.store.save_app(&b.app);
                }
            }
            // Restart service with LAN bind override after validation succeeded.
            let _ = state.supervisor.stop_service(&service_id).await;
            let mut lan_svc = lan_target_svc;
            lan_svc.args = plan.modified_args.clone();
            lan_svc.url = Some(plan.lan_url.clone());
            approve_service(
                &mut lan_svc,
                Some("User-confirmed LAN QR bind override".into()),
            );
            let base = build_project_env(state, &rt_cfg).await;
            match state
                .supervisor
                .start_service(
                    &lan_svc,
                    &base,
                    &plan.extra_env,
                    true,
                    plan.original_bind_host.clone(),
                    Some(plan.lan_url.clone()),
                    false,
                )
                .await
            {
                Ok(_) => {
                    state
                        .active_lan_urls
                        .write()
                        .await
                        .insert(service_id.clone(), plan.lan_url.clone());
                    state.audit.record(
                        "lan",
                        "enable",
                        format!("{} -> {}", svc.name, plan.lan_url),
                        true,
                    );
                    let _ = state.ui_tx.try_send(EngineEvent::LanPlanReady(plan));
                    send_toast(
                        state,
                        "Service exposed on LAN. Use 'Restore Localhost' anytime.".into(),
                        false,
                    )
                    .await;
                }
                Err(e) => send_toast(state, e.to_string(), true).await,
            }
            refresh_ports(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::RestoreLocalhostForService { service_id } => {
            state.active_lan_urls.write().await.remove(&service_id);
            let _ = state.supervisor.stop_service(&service_id).await;
            if let Err(e) = start_service_with_deps(state, &service_id).await {
                send_toast(state, e.to_string(), true).await;
            } else {
                state
                    .audit
                    .record("lan", "restore_localhost", &service_id, true);
                send_toast(
                    state,
                    "Restored service to localhost (127.0.0.1).".into(),
                    false,
                )
                .await;
            }
            refresh_ports(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::UpdateAppConfig { config } => {
            if let Err(e) = state.store.save_app(&config) {
                send_toast(state, e.to_string(), true).await;
                return;
            }
            state
                .supervisor
                .update_config(SupervisorConfig {
                    stop_grace_period: Duration::from_millis(config.general.stop_grace_period_ms),
                    crash_defaults: config.crash_recovery.clone(),
                })
                .await;
            state.bundle.write().await.app = config;
            send_toast(state, "Settings saved.".into(), false).await;
            push_snapshot(state).await;
        }
        EngineCommand::RotateMcpToken => match state.store.rotate_mcp_token() {
            Ok(tok) => {
                state.redactor.register_secret(tok.clone());
                *state.mcp_token.write().await = tok;
                state
                    .audit
                    .record("mcp", "rotate_token", "MCP HTTP bearer token rotated", true);
                send_toast(state, "Rotated MCP HTTP bearer token.".into(), false).await;
                push_snapshot(state).await;
            }
            Err(e) => send_toast(state, e.to_string(), true).await,
        },
        EngineCommand::ReloadConfig => {
            match state.store.load_all() {
                Ok(b) => {
                    *state.bundle.write().await = b;
                    send_toast(state, "Configuration reloaded from disk.".into(), false).await;
                }
                Err(e) => send_toast(state, e.to_string(), true).await,
            }
            refresh_system_services(state).await;
            push_snapshot(state).await;
        }
        EngineCommand::RestoreBackup { backup_path } => {
            match state.store.restore_backup(&backup_path) {
                Ok(target) => {
                    if let Ok(b) = state.store.load_all() {
                        *state.bundle.write().await = b;
                    }
                    state.audit.record(
                        "config",
                        "restore_backup",
                        format!("Restored {}", target.display()),
                        true,
                    );
                    send_toast(
                        state,
                        format!(
                            "Restored backup to {}. Previous file backed up.",
                            target.display()
                        ),
                        false,
                    )
                    .await;
                    push_snapshot(state).await;
                }
                Err(e) => {
                    state
                        .audit
                        .record("config", "restore_backup_failed", e.to_string(), false);
                    send_toast(state, format!("Backup restore failed: {e}"), true).await;
                }
            }
        }
        EngineCommand::CompleteOnboarding => {
            let mut b = state.bundle.write().await;
            b.app.general.onboarding_completed = true;
            let _ = state.store.save_app(&b.app);
            drop(b);
            push_snapshot(state).await;
        }
        EngineCommand::ReopenOnboarding => {
            let mut b = state.bundle.write().await;
            b.app.general.onboarding_completed = false;
            let _ = state.store.save_app(&b.app);
            drop(b);
            push_snapshot(state).await;
        }
        EngineCommand::RunDoctor => {
            refresh_system_services(state).await;
            refresh_ports(state).await;
            let docker = detect_docker_status().await;
            *state.docker.write().await = docker;
            push_snapshot(state).await;
            send_toast(state, "Environment health check refreshed.".into(), false).await;
        }
        EngineCommand::QuitStopAll | EngineCommand::QuitDetach => {}
    }
}

async fn start_service_with_deps(state: &Arc<EngineState>, service_id: &str) -> Result<()> {
    start_services_ordered(state, &[service_id.to_string()]).await
}

async fn start_services_ordered(state: &Arc<EngineState>, targets: &[String]) -> Result<()> {
    let all_svcs = collect_all_services(state).await;
    let deps_map: BTreeMap<String, Vec<String>> = all_svcs
        .iter()
        .map(|s| (s.id.clone(), s.depends_on.clone()))
        .collect();
    let plan = build_dependency_plan(targets, &deps_map)?;

    let sys_defs = current_system_service_defs(state).await;
    let mut failed: BTreeSet<String> = BTreeSet::new();
    let mut blocked: BTreeSet<String> = BTreeSet::new();
    let mut reserved_ports: BTreeSet<u16> = BTreeSet::new();

    for wave in plan.startup_waves {
        for sid in wave {
            if blocked.contains(&sid) {
                state
                    .supervisor
                    .set_status_state(
                        &sid,
                        ServiceLifecycle::BlockedByDependency,
                        Some("Prerequisite service failed or is blocked".into()),
                    )
                    .await;
                continue;
            }
            // Handle system service dependency if referenced.
            if let Some(sys_def) = sys_defs.iter().find(|d| d.id == sid) {
                let snap = tokio::task::spawn_blocking(query_launchctl_snapshot)
                    .await
                    .unwrap_or_default();
                let st = inspect_system_service(sys_def, &snap, false);
                if st.state != crate::system::SystemServiceState::Running {
                    let def_c = sys_def.clone();
                    let start_res =
                        tokio::task::spawn_blocking(move || start_system_service(&def_c)).await;
                    if !matches!(start_res, Ok(Ok(_))) {
                        failed.insert(sid.clone());
                        blocked.extend(transitive_dependents(&sid, &deps_map));
                        continue;
                    }
                }
                if let Some(ref probe) = sys_def.readiness_probe {
                    let outcome = wait_until_ready(probe).await;
                    if !outcome.healthy {
                        failed.insert(sid.clone());
                        blocked.extend(transitive_dependents(&sid, &deps_map));
                    }
                }
                continue;
            }

            let Some((svc, rt_cfg)) = find_service_and_runtime(state, &sid).await else {
                continue;
            };
            // Check approval before port probe / start.
            if let Err(DevPanelError::ApprovalRequired { .. }) =
                crate::security::approval::ensure_service_approved(&svc)
            {
                state
                    .supervisor
                    .set_status_state(
                        &sid,
                        ServiceLifecycle::NeedsApproval,
                        Some("Explicit approval required before starting".into()),
                    )
                    .await;
                failed.insert(sid.clone());
                blocked.extend(transitive_dependents(&sid, &deps_map));
                continue;
            }

            // Non-destructive port check before launching; dynamically pick the next free port
            // when `auto_reassign_port` is enabled and the framework supports port overrides.
            let auto_reassign = state.bundle.read().await.app.general.auto_reassign_port;
            let mut dynamic_override: Option<(Vec<String>, u16, String)> = None;
            let mut dynamic_env = BTreeMap::new();
            let mut effective_probe = svc.readiness_probe.clone();

            if let Some(port) = svc.port
                && !state.supervisor.is_running(&sid).await
            {
                let pids = collect_managed_pids(state).await;
                let already_reserved = reserved_ports.contains(&port);
                let svcs_c = all_svcs.clone();
                let pids_c = pids.clone();
                let avail = tokio::task::spawn_blocking(move || {
                    check_port_availability(port, &svcs_c, &pids_c)
                })
                .await
                .unwrap_or(crate::system::PortAvailability {
                    port,
                    ipv4_loopback_free: true,
                    ipv6_loopback_free: true,
                    ipv4_any_free: true,
                    listeners: Vec::new(),
                    available: true,
                    suggested_free_port: None,
                });
                if already_reserved || !avail.available {
                    let owner = if already_reserved {
                        "another service starting in this batch".into()
                    } else {
                        avail
                            .listeners
                            .first()
                            .map(|l| format!("{} (pid {})", l.process_name, l.pid))
                            .unwrap_or_else(|| "another process".into())
                    };
                    if auto_reassign
                        && supports_dynamic_port(&svc)
                        && let Some(new_port) = find_next_free_port_avoiding(
                            port.saturating_add(1),
                            200,
                            &reserved_ports,
                        )
                    {
                        reserved_ports.insert(new_port);
                        let plan = build_dynamic_port_plan(&svc, new_port);
                        dynamic_env = plan.extra_env;
                        if let Some(ref probe) = svc.readiness_probe {
                            effective_probe = Some(rewrite_probe_port(probe, port, new_port));
                        }
                        dynamic_override = Some((plan.modified_args, new_port, plan.active_url));
                        state.audit.record(
                            "ports",
                            "auto_reassign_port",
                            format!("{} {} -> {}", svc.name, port, new_port),
                            true,
                        );
                        send_toast(
                            state,
                            format!(
                                "Port {port} is busy ({owner}). Started '{}' dynamically on port {new_port}.",
                                svc.name
                            ),
                            false,
                        )
                        .await;
                    } else {
                        state
                            .supervisor
                            .set_status_state(
                                &sid,
                                ServiceLifecycle::PortConflict,
                                Some(format!("Port {port} is already in use by {owner}")),
                            )
                            .await;
                        failed.insert(sid.clone());
                        blocked.extend(transitive_dependents(&sid, &deps_map));
                        continue;
                    }
                } else {
                    reserved_ports.insert(port);
                }
            }

            let base_env = build_project_env(state, &rt_cfg).await;
            match state
                .supervisor
                .start_service_with_port_override(
                    &svc,
                    &base_env,
                    &dynamic_env,
                    false,
                    None,
                    None,
                    false,
                    dynamic_override,
                )
                .await
            {
                Ok(_) => {
                    if let Some(ref probe) = effective_probe {
                        let outcome = wait_until_ready(probe).await;
                        state
                            .supervisor
                            .set_probe_result(&sid, outcome.healthy, outcome.detail.clone())
                            .await;
                        if !outcome.healthy {
                            failed.insert(sid.clone());
                            blocked.extend(transitive_dependents(&sid, &deps_map));
                        }
                    }
                }
                Err(e) => {
                    state
                        .supervisor
                        .set_status_state(&sid, ServiceLifecycle::Failed, Some(e.to_string()))
                        .await;
                    failed.insert(sid.clone());
                    blocked.extend(transitive_dependents(&sid, &deps_map));
                }
            }
        }
    }

    if !failed.is_empty() {
        return Err(DevPanelError::DependencyBlocked {
            service: format!("{} blocked service(s)", blocked.len()),
            dependency: failed.into_iter().collect::<Vec<_>>().join(", "),
            reason: "Check service status, approval, or port conflicts".into(),
        });
    }
    Ok(())
}

async fn start_uds_server(state: Arc<EngineState>) -> Option<tokio::sync::oneshot::Sender<()>> {
    let sock_path = state.store.paths.socket_path.clone();
    if sock_path.to_string_lossy().len() >= 103 {
        tracing::error!(
            "UDS socket path exceeds macOS sun_path limit: {}",
            sock_path.display()
        );
        return None;
    }
    if sock_path.exists() {
        let _ = std::fs::remove_file(&sock_path);
    }
    if let Some(parent) = sock_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let listener = match UnixListener::bind(&sock_path) {
        Ok(l) => l,
        Err(e) => {
            tracing::error!(
                "Failed to bind UDS IPC socket at {}: {e}",
                sock_path.display()
            );
            return None;
        }
    };
    if let Err(e) = harden_socket_permissions(&sock_path) {
        tracing::error!("Failed to enforce 0600 permissions on socket: {e}");
        let _ = std::fs::remove_file(&sock_path);
        return None;
    }

    *state.uds_listening.write().await = true;
    let (cancel_tx, mut cancel_rx) = tokio::sync::oneshot::channel::<()>();
    let srv_state = state.clone();

    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut cancel_rx => break,
                accepted = listener.accept() => {
                    match accepted {
                        Ok((stream, _addr)) => {
                            let st = srv_state.clone();
                            tokio::spawn(async move {
                                handle_uds_client(st, stream).await;
                            });
                        }
                        Err(e) => {
                            tracing::warn!("UDS accept error: {e}");
                        }
                    }
                }
            }
        }
        *srv_state.uds_listening.write().await = false;
    });

    Some(cancel_tx)
}

async fn handle_uds_client(state: Arc<EngineState>, stream: UnixStream) {
    if let Err(e) = verify_peer_uid(&stream) {
        state
            .audit
            .record("ipc", "reject_peer", e.to_string(), false);
        return;
    }
    use tokio::io::AsyncReadExt;
    const MAX_IPC_LINE_BYTES: u64 = 1024 * 1024;
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half.take(MAX_IPC_LINE_BYTES));
    let mut line = String::new();
    match tokio::time::timeout(Duration::from_secs(10), reader.read_line(&mut line)).await {
        Ok(Ok(n)) if n > 0 && ((n as u64) < MAX_IPC_LINE_BYTES || line.ends_with('\n')) => {}
        _ => return,
    }

    let response = match serde_json::from_str::<IpcRequest>(&line) {
        Ok(req) => dispatch_ipc_request(&state, req).await,
        Err(e) => IpcResponse::err(format!("Invalid IPC request: {e}")),
    };

    if let Ok(mut out) = serde_json::to_vec(&response) {
        out.push(b'\n');
        let _ = write_half.write_all(&out).await;
    }
}

async fn dispatch_ipc_request(state: &Arc<EngineState>, req: IpcRequest) -> IpcResponse {
    if let Err(e) = validate_ipc_request(&req) {
        return IpcResponse::err(e.to_string());
    }
    match req {
        IpcRequest::ListProjects => {
            state
                .audit
                .record("mcp", "list_projects", "UDS request", true);
            let b = state.bundle.read().await;
            let items: Vec<ProjectSummaryDto> = b
                .projects
                .projects
                .iter()
                .map(|p| ProjectSummaryDto {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    root_path: p.root_path.to_string_lossy().into_owned(),
                    group_id: p.group_id.clone(),
                    stacks: p
                        .detected_stacks
                        .iter()
                        .map(|s| s.display_name().to_string())
                        .collect(),
                    service_count: p.services.len(),
                })
                .collect();
            IpcResponse::success(items)
        }
        IpcRequest::ListServices => {
            state
                .audit
                .record("mcp", "list_services", "UDS request", true);
            let b = state.bundle.read().await;
            let statuses = state.supervisor.all_statuses().await;
            let mut items = Vec::new();
            for p in &b.projects.projects {
                for s in &p.services {
                    let st = statuses
                        .get(&s.id)
                        .cloned()
                        .unwrap_or_else(|| ServiceRuntimeStatus::stopped(&s.id));
                    items.push(ServiceSummaryDto {
                        id: s.id.clone(),
                        project_id: p.id.clone(),
                        project_name: p.name.clone(),
                        name: s.name.clone(),
                        stack: s.stack.as_ref().map(|k| k.display_name().to_string()),
                        port: s.port,
                        approved: s.approval.approved,
                        status: st,
                    });
                }
            }
            IpcResponse::success(items)
        }
        IpcRequest::GetServiceStatus { service_id } => {
            state
                .audit
                .record("mcp", "get_service_status", &service_id, true);
            if find_service_and_runtime(state, &service_id).await.is_none() {
                return IpcResponse::err(format!("Service '{service_id}' not found"));
            }
            let st = state.supervisor.status(&service_id).await;
            IpcResponse::success(st)
        }
        IpcRequest::StartService { service_id } => {
            state
                .audit
                .record("mcp", "start_service", &service_id, true);
            if find_service_and_runtime(state, &service_id).await.is_none() {
                return IpcResponse::err(format!("Service '{service_id}' not found"));
            }
            match start_service_with_deps(state, &service_id).await {
                Ok(()) => {
                    push_snapshot(state).await;
                    IpcResponse::success(state.supervisor.status(&service_id).await)
                }
                Err(e) => IpcResponse::err(e.to_string()),
            }
        }
        IpcRequest::StopService { service_id } => {
            state.audit.record("mcp", "stop_service", &service_id, true);
            if find_service_and_runtime(state, &service_id).await.is_none() {
                return IpcResponse::err(format!("Service '{service_id}' not found"));
            }
            match state.supervisor.stop_service(&service_id).await {
                Ok(()) => {
                    push_snapshot(state).await;
                    IpcResponse::success(state.supervisor.status(&service_id).await)
                }
                Err(e) => IpcResponse::err(e.to_string()),
            }
        }
        IpcRequest::RestartService { service_id } => {
            state
                .audit
                .record("mcp", "restart_service", &service_id, true);
            let Some((svc, _)) = find_service_and_runtime(state, &service_id).await else {
                return IpcResponse::err(format!("Service '{service_id}' not found"));
            };
            if let Err(e) = crate::security::approval::ensure_service_approved(&svc) {
                return IpcResponse::err(e.to_string());
            }
            let _ = state.supervisor.stop_service(&service_id).await;
            match start_service_with_deps(state, &service_id).await {
                Ok(()) => {
                    push_snapshot(state).await;
                    IpcResponse::success(state.supervisor.status(&service_id).await)
                }
                Err(e) => IpcResponse::err(e.to_string()),
            }
        }
        IpcRequest::ReadLogs {
            service_id,
            limit,
            offset,
            stream,
            search,
        } => {
            let max_allowed = state
                .bundle
                .read()
                .await
                .app
                .mcp
                .max_log_lines
                .clamp(1, 500);
            let bounded_limit = limit.unwrap_or(100).clamp(1, max_allowed);
            state.audit.record(
                "mcp",
                "read_logs",
                format!(
                    "service={} limit={bounded_limit}",
                    service_id.as_deref().unwrap_or("all")
                ),
                true,
            );
            let entries = state.logs.query(&LogQuery {
                service_ids: service_id.map(|id| vec![id]),
                stream,
                search,
                use_regex: false,
                limit: bounded_limit,
                offset: offset.unwrap_or(0),
            });
            // Logs are already redacted on ingestion; redact once more at boundary for defense in depth.
            let lines: Vec<LogLineDto> = entries
                .into_iter()
                .map(|e| LogLineDto {
                    seq: e.seq,
                    timestamp: e.timestamp.to_rfc3339(),
                    service_id: e.service_id,
                    service_name: e.service_name,
                    stream: e.stream,
                    text: state.redactor.redact(&e.plain),
                })
                .collect();
            IpcResponse::success(lines)
        }
    }
}

async fn current_system_service_defs(state: &Arc<EngineState>) -> Vec<SystemServiceDef> {
    let mut user_defs = state.bundle.read().await.system_services.services.clone();
    user_defs.extend(state.registry.contributed_services());
    discover_system_services(&user_defs)
}

async fn refresh_system_services(state: &Arc<EngineState>) {
    let user_ids: BTreeSet<String> = state
        .bundle
        .read()
        .await
        .system_services
        .services
        .iter()
        .map(|s| s.id.clone())
        .collect();
    let defs = current_system_service_defs(state).await;
    let mut statuses = tokio::task::spawn_blocking(move || {
        let snap = query_launchctl_snapshot();
        defs.iter()
            .map(|d| inspect_system_service(d, &snap, !user_ids.contains(&d.id)))
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();

    for st in &mut statuses {
        if let Some(ref probe) = st.def.readiness_probe {
            let outcome = run_probe_once(probe).await;
            st.probe_healthy = Some(outcome.healthy);
            st.probe_detail = Some(format!("{} ({}ms)", outcome.detail, outcome.latency_ms));
        }
    }

    *state.system_services.write().await = statuses;
}

async fn refresh_ports(state: &Arc<EngineState>) {
    let svcs = collect_all_services(state).await;
    let pids = collect_managed_pids(state).await;
    let ports = tokio::task::spawn_blocking(move || discover_listening_ports(&svcs, &pids))
        .await
        .unwrap_or_default();
    *state.ports.write().await = ports;
}

async fn collect_all_services(state: &Arc<EngineState>) -> Vec<ServiceConfig> {
    state
        .bundle
        .read()
        .await
        .projects
        .projects
        .iter()
        .flat_map(|p| p.services.clone())
        .collect()
}

async fn collect_managed_pids(state: &Arc<EngineState>) -> BTreeMap<String, ProcessIdentity> {
    state
        .supervisor
        .all_statuses()
        .await
        .into_iter()
        .filter_map(|(k, v)| {
            let id = v.identity?;
            if is_same_process(&id) {
                Some((k, id))
            } else {
                None
            }
        })
        .collect()
}

async fn find_service_and_runtime(
    state: &Arc<EngineState>,
    service_id: &str,
) -> Option<(ServiceConfig, crate::models::ProjectRuntimeConfig)> {
    let b = state.bundle.read().await;
    for p in &b.projects.projects {
        if let Some(svc) = p.services.iter().find(|s| s.id == service_id) {
            return Some((svc.clone(), p.runtime.clone()));
        }
    }
    None
}

async fn build_project_env(
    state: &Arc<EngineState>,
    rt_cfg: &crate::models::ProjectRuntimeConfig,
) -> BTreeMap<String, String> {
    let mut env = state.shell_env.read().await.vars.clone();
    let rt_overrides = state
        .runtimes
        .read()
        .await
        .resolve_env_overrides(rt_cfg, &env);
    for (k, v) in rt_overrides {
        env.insert(k, v);
    }
    env
}

async fn push_snapshot(state: &Arc<EngineState>) {
    let b = state.bundle.read().await;
    let shell_env = state.shell_env.read().await;
    let runtimes = state.runtimes.read().await;
    let lan_urls = state.active_lan_urls.read().await;
    let mut statuses = state.supervisor.all_statuses().await;
    for (sid, url) in lan_urls.iter() {
        if let Some(st) = statuses.get_mut(sid) {
            st.lan_active = true;
            st.lan_url = Some(url.clone());
            st.active_url = Some(url.clone());
        }
    }
    let system_services = state.system_services.read().await.clone();
    let ports = state.ports.read().await.clone();
    let docker = state.docker.read().await.clone();
    let uds_listening = *state.uds_listening.read().await;

    let mut diagnoses = BTreeMap::new();
    for (sid, st) in &statuses {
        if matches!(
            st.lifecycle,
            ServiceLifecycle::Crashed | ServiceLifecycle::Failed | ServiceLifecycle::PortConflict
        ) {
            let recent: Vec<String> = state
                .logs
                .query(&LogQuery {
                    service_ids: Some(vec![sid.clone()]),
                    limit: 50,
                    ..Default::default()
                })
                .into_iter()
                .map(|l| l.plain)
                .collect();
            let err_str = st.last_error.as_deref().unwrap_or("");
            if let Some(diag) = diagnose_failure(err_str, &recent) {
                diagnoses.insert(sid.clone(), diag);
            }
        }
    }

    let doctor = run_doctor(
        &state.store.paths,
        shell_env.captured_ok,
        &shell_env.shell,
        uds_listening,
        &b.projects.projects,
        &statuses,
        &system_services,
        &ports,
        &docker,
        &runtimes,
    );
    let diagnostics_text =
        format_redacted_diagnostics_report(&doctor, env!("CARGO_PKG_VERSION"), &state.redactor);

    let snapshot = EngineSnapshot {
        paths: state.store.paths.clone(),
        config: b.app.clone(),
        projects: b.projects.projects.clone(),
        groups: b.profiles.groups.clone(),
        profiles: b.profiles.profiles.clone(),
        statuses,
        system_services,
        ports,
        docker,
        runtimes: runtimes.clone(),
        shell_env_ok: shell_env.captured_ok,
        shell_name: shell_env.shell.clone(),
        shell_note: shell_env.note.clone(),
        lan_ip: detect_lan_ipv4(),
        modules: state.registry.summaries(),
        mcp_token: state.mcp_token.read().await.clone(),
        uds_listening,
        audit_events: state.audit.recent(80),
        config_notices: b.notices.clone(),
        backups: state.store.list_backups(),
        total_log_lines: state.logs.total_merged_count(),
        doctor,
        diagnostics_text,
        diagnoses,
    };
    let _ = state
        .ui_tx
        .try_send(EngineEvent::Snapshot(Box::new(snapshot)));
}

async fn send_toast(state: &Arc<EngineState>, message: String, is_error: bool) {
    let safe = state.redactor.redact(&message);
    let _ = state.ui_tx.try_send(EngineEvent::Toast {
        message: safe,
        is_error,
    });
}

/// Convenience helper for headless integration tests and CLI diagnostics.
pub async fn send_ipc_direct(paths: &AppPaths, req: &IpcRequest) -> Result<IpcResponse> {
    crate::ipc::send_ipc_request(&paths.socket_path, req).await
}

/// Exposes a helper lock type for potential future shared runtime usage.
pub type SharedMutex<T> = Mutex<T>;
