use crate::audit::AuditLog;
use crate::config::ConfigStore;
use crate::error::{DevPanelError, Result};
use crate::models::{
    ActionExecution, ActionStatus, CrashRecoveryDefaults, CustomAction, LogStream, ProcessIdentity,
    ProcessLease, RestartPolicy, RuntimeState, ServiceConfig, ServiceLifecycle,
    ServiceRuntimeStatus,
};
use crate::process::logs::LogStore;
use crate::process::platform::{
    capture_process_identity, collect_descendant_pids, is_same_process, signal_descendants_safe,
    signal_process_group_safe, verify_ownership,
};
use crate::security::SecretRedactor;
use crate::security::approval::{ensure_action_approved, ensure_service_approved};
use crate::security::cmd_safety::{enforce_command_allowed, validate_argv};
use crate::security::env_file::load_env_file_views;
use chrono::Utc;
use nix::sys::signal::Signal;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use sysinfo::{Pid as SysPid, ProcessesToUpdate, System};
use tokio::io::BufReader;
use tokio::process::Command;
use tokio::sync::{Mutex, RwLock, mpsc, oneshot};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct SupervisorConfig {
    pub stop_grace_period: Duration,
    pub crash_defaults: CrashRecoveryDefaults,
}

impl Default for SupervisorConfig {
    fn default() -> Self {
        Self {
            stop_grace_period: Duration::from_secs(5),
            crash_defaults: CrashRecoveryDefaults::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum SupervisorEvent {
    StatusChanged(ServiceRuntimeStatus),
    LogLine {
        service_id: String,
        stream: LogStream,
    },
    ActionUpdated(ActionExecution),
    /// Emitted when a service with active LAN exposure stops so the caller can restore localhost.
    LanRestoreNeeded {
        service_id: String,
        original_bind_host: Option<String>,
    },
}

struct RunningHandle {
    service_name: String,
    identity: ProcessIdentity,
    stop_tx: Option<oneshot::Sender<StopReason>>,
    intentional_stop: bool,
    lan_was_active: bool,
    original_bind_host: Option<String>,
    restart_policy: RestartPolicy,
    service_snapshot: ServiceConfig,
    extra_env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StopReason {
    UserStop,
    Detach,
}

/// Supervises managed project services in isolated process groups with macOS PID-reuse
/// protection, orphan cleanup, non-blocking ANSI log streaming, tree-wide CPU/RSS sampling,
/// and exponential-backoff crash recovery.
#[derive(Clone)]
pub struct ProcessSupervisor {
    config: Arc<RwLock<SupervisorConfig>>,
    statuses: Arc<RwLock<BTreeMap<String, ServiceRuntimeStatus>>>,
    handles: Arc<Mutex<HashMap<String, RunningHandle>>>,
    logs: Arc<LogStore>,
    redactor: Arc<SecretRedactor>,
    store: Arc<ConfigStore>,
    audit: AuditLog,
    events_tx: mpsc::Sender<SupervisorEvent>,
    sysinfo: Arc<Mutex<System>>,
    restart_attempts: Arc<Mutex<HashMap<String, u32>>>,
    restart_gen: Arc<Mutex<HashMap<String, u64>>>,
}

impl ProcessSupervisor {
    pub fn new(
        config: SupervisorConfig,
        logs: Arc<LogStore>,
        redactor: Arc<SecretRedactor>,
        store: Arc<ConfigStore>,
        audit: AuditLog,
        events_tx: mpsc::Sender<SupervisorEvent>,
    ) -> Self {
        Self {
            config: Arc::new(RwLock::new(config)),
            statuses: Arc::new(RwLock::new(BTreeMap::new())),
            handles: Arc::new(Mutex::new(HashMap::new())),
            logs,
            redactor,
            store,
            audit,
            events_tx,
            sysinfo: Arc::new(Mutex::new(System::new())),
            restart_attempts: Arc::new(Mutex::new(HashMap::new())),
            restart_gen: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Cancels any queued crash-recovery restart for `service_id` (called on stop, delete, or edit).
    pub async fn cancel_pending_restart(&self, service_id: &str) {
        let mut gens = self.restart_gen.lock().await;
        let next = gens.get(service_id).copied().unwrap_or(0).wrapping_add(1);
        gens.insert(service_id.to_string(), next);
    }

    pub async fn update_config(&self, cfg: SupervisorConfig) {
        *self.config.write().await = cfg;
    }

    pub async fn status(&self, service_id: &str) -> ServiceRuntimeStatus {
        self.statuses
            .read()
            .await
            .get(service_id)
            .cloned()
            .unwrap_or_else(|| ServiceRuntimeStatus::stopped(service_id))
    }

    pub async fn all_statuses(&self) -> BTreeMap<String, ServiceRuntimeStatus> {
        self.statuses.read().await.clone()
    }

    pub async fn is_running(&self, service_id: &str) -> bool {
        let handles = self.handles.lock().await;
        if let Some(h) = handles.get(service_id) {
            is_same_process(&h.identity)
        } else {
            false
        }
    }

    pub async fn set_status_state(
        &self,
        service_id: &str,
        lifecycle: ServiceLifecycle,
        last_error: Option<String>,
    ) {
        let mut statuses = self.statuses.write().await;
        let entry = statuses
            .entry(service_id.to_string())
            .or_insert_with(|| ServiceRuntimeStatus::stopped(service_id));
        entry.lifecycle = lifecycle;
        if let Some(err) = last_error {
            entry.last_error = Some(self.redactor.redact(&err));
        }
        let cloned = entry.clone();
        drop(statuses);
        let _ = self
            .events_tx
            .try_send(SupervisorEvent::StatusChanged(cloned));
    }

    pub async fn set_probe_result(&self, service_id: &str, healthy: bool, detail: String) {
        let mut statuses = self.statuses.write().await;
        let entry = statuses
            .entry(service_id.to_string())
            .or_insert_with(|| ServiceRuntimeStatus::stopped(service_id));
        entry.probe_healthy = Some(healthy);
        entry.probe_detail = Some(detail);
        let cloned = entry.clone();
        drop(statuses);
        let _ = self
            .events_tx
            .try_send(SupervisorEvent::StatusChanged(cloned));
    }

    /// Inspects persisted `state.json` leases on startup. Re-attaches verified live processes
    /// owned by the current user and drops stale/reused entries without touching foreign PIDs.
    pub async fn reattach_from_leases(&self, known_services: &[ServiceConfig]) -> Vec<String> {
        let state = match self.store.load_state() {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let mut reattached = Vec::new();
        let mut surviving = BTreeMap::new();

        for (service_id, lease) in state.leases {
            let Some(svc) = known_services.iter().find(|s| s.id == service_id) else {
                // Unknown service lease: do NOT kill blindly if PID was reused; only drop stale lease.
                tracing::info!("Dropping lease for removed service '{service_id}'");
                continue;
            };
            match verify_ownership(&lease.identity) {
                Ok(live) => {
                    let status = ServiceRuntimeStatus {
                        service_id: service_id.clone(),
                        lifecycle: ServiceLifecycle::Running,
                        identity: Some(live),
                        started_at: Some(lease.started_at),
                        exit_code: None,
                        last_error: None,
                        cpu_percent: 0.0,
                        rss_bytes: 0,
                        child_count: 0,
                        restart_count: 0,
                        probe_healthy: None,
                        probe_detail: Some("Re-attached after DevPanel relaunch".into()),
                        lan_active: lease.lan_was_active,
                        lan_url: None,
                        active_url: lease
                            .port
                            .map(|p| format!("http://127.0.0.1:{p}"))
                            .or_else(|| svc.browser_url()),
                        active_port: lease.port,
                    };
                    self.statuses
                        .write()
                        .await
                        .insert(service_id.clone(), status.clone());
                    let _ = self
                        .events_tx
                        .try_send(SupervisorEvent::StatusChanged(status));

                    self.handles.lock().await.insert(
                        service_id.clone(),
                        RunningHandle {
                            service_name: svc.name.clone(),
                            identity: live,
                            stop_tx: None,
                            intentional_stop: false,
                            lan_was_active: lease.lan_was_active,
                            original_bind_host: lease.original_bind_host.clone(),
                            restart_policy: svc.restart_policy.unwrap_or(RestartPolicy::Disabled),
                            service_snapshot: svc.clone(),
                            extra_env: BTreeMap::new(),
                        },
                    );
                    self.logs.push(
                        &service_id,
                        &svc.name,
                        LogStream::System,
                        &format!(
                            "Re-attached to running service (pid={}, pgid={})",
                            live.pid, live.pgid
                        ),
                    );
                    self.audit.record(
                        "process",
                        "reattach",
                        format!("{} (pid={})", svc.name, live.pid),
                        true,
                    );
                    surviving.insert(service_id.clone(), lease);
                    reattached.push(service_id);
                }
                Err(e) => {
                    tracing::info!("Lease for '{}' is stale ({e}); removing", svc.name);
                    if lease.lan_was_active {
                        let _ = self.events_tx.try_send(SupervisorEvent::LanRestoreNeeded {
                            service_id: service_id.clone(),
                            original_bind_host: lease.original_bind_host,
                        });
                    }
                }
            }
        }

        let _ = self.store.save_state(&RuntimeState {
            leases: surviving,
            last_updated: Utc::now(),
            ..Default::default()
        });
        reattached
    }

    /// Starts a managed service in an isolated process group after verifying approval and safety.
    #[allow(clippy::too_many_arguments)]
    pub fn start_service<'a>(
        &'a self,
        svc: &'a ServiceConfig,
        base_env: &'a BTreeMap<String, String>,
        extra_env: &'a BTreeMap<String, String>,
        lan_active: bool,
        original_bind_host: Option<String>,
        lan_url: Option<String>,
        is_auto_restart: bool,
    ) -> futures::future::BoxFuture<'a, Result<ProcessIdentity>> {
        self.start_service_with_port_override(
            svc,
            base_env,
            extra_env,
            lan_active,
            original_bind_host,
            lan_url,
            is_auto_restart,
            None,
        )
    }

    /// Starts a managed service while applying a runtime-only dynamic port override
    /// `(effective_args, effective_port, effective_url)` after verifying approval on the
    /// unmodified saved `ServiceConfig`.
    #[allow(clippy::too_many_arguments)]
    pub fn start_service_with_port_override<'a>(
        &'a self,
        svc: &'a ServiceConfig,
        base_env: &'a BTreeMap<String, String>,
        extra_env: &'a BTreeMap<String, String>,
        lan_active: bool,
        original_bind_host: Option<String>,
        lan_url: Option<String>,
        is_auto_restart: bool,
        port_override: Option<(Vec<String>, u16, String)>,
    ) -> futures::future::BoxFuture<'a, Result<ProcessIdentity>> {
        Box::pin(async move {
            // 1. Always verify approval against the UNMODIFIED saved service config.
            let fp = ensure_service_approved(svc)?;
            let effective_args: &[String] = port_override
                .as_ref()
                .map(|(args, _, _)| args.as_slice())
                .unwrap_or(&svc.args);
            let effective_port = port_override
                .as_ref()
                .map(|(_, port, _)| *port)
                .or(svc.port);
            let effective_override_url = port_override.as_ref().map(|(_, _, url)| url.as_str());
            let effective_cmd_display = if effective_args.is_empty() {
                svc.command.clone()
            } else {
                format!("{} {}", svc.command, effective_args.join(" "))
            };
            validate_argv(&svc.command, effective_args)?;
            enforce_command_allowed(&effective_cmd_display)?;

            // 2. Check cwd exists.
            if !svc.cwd.is_dir() {
                return Err(DevPanelError::Validation(format!(
                    "Working directory does not exist: {}",
                    svc.cwd.display()
                )));
            }

            // 3. Avoid duplicate start if already running.
            if self.is_running(&svc.id).await {
                let status = self.status(&svc.id).await;
                if let Some(id) = status.identity {
                    return Ok(id);
                }
            }

            if !is_auto_restart {
                self.restart_attempts.lock().await.remove(&svc.id);
            }

            // 4. Build environment & register `.env` secret values with redactor BEFORE spawn.
            let mut spawn_env = base_env.clone();
            if let Some(ref env_file) = svc.env_file {
                let env_path = if env_file.is_absolute() {
                    env_file.clone()
                } else {
                    svc.cwd.join(env_file)
                };
                if env_path.is_file()
                    && let Ok(entries) = load_env_file_views(&env_path)
                {
                    for entry in entries {
                        if entry.is_secret {
                            self.redactor.register_secret(entry.raw_value.clone());
                        }
                        spawn_env.insert(entry.key, entry.raw_value);
                    }
                }
            }
            // Register explicit secret env vars configured on the service.
            for (k, v) in &svc.env {
                if crate::security::env_file::is_secret_key(k) {
                    self.redactor.register_secret(v.clone());
                }
                spawn_env.insert(k.clone(), v.clone());
            }
            for (k, v) in extra_env {
                spawn_env.insert(k.clone(), v.clone());
            }
            // Preserve ANSI colors for rich log rendering.
            spawn_env
                .entry("FORCE_COLOR".into())
                .or_insert_with(|| "1".into());
            spawn_env
                .entry("CLICOLOR_FORCE".into())
                .or_insert_with(|| "1".into());

            // 5. Update status to Starting.
            let mut st = ServiceRuntimeStatus::stopped(&svc.id);
            st.lifecycle = ServiceLifecycle::Starting;
            st.lan_active = lan_active;
            st.lan_url = lan_url.clone();
            st.active_port = effective_port;
            st.active_url = lan_url
                .clone()
                .or_else(|| effective_override_url.map(str::to_string))
                .or_else(|| svc.browser_url());
            st.restart_count = self
                .restart_attempts
                .lock()
                .await
                .get(&svc.id)
                .copied()
                .unwrap_or(0);
            self.statuses
                .write()
                .await
                .insert(svc.id.clone(), st.clone());
            let _ = self.events_tx.try_send(SupervisorEvent::StatusChanged(st));

            // 6. Spawn in its own process group (`process_group(0)`).
            let mut cmd = if svc.use_shell {
                let mut c = Command::new("/bin/sh");
                let shell_cmd = if effective_args.is_empty() {
                    svc.command.clone()
                } else {
                    let quoted_args: Vec<String> = effective_args
                        .iter()
                        .map(|a| format!("'{}'", a.replace('\'', "'\\''")))
                        .collect();
                    format!("{} {}", svc.command, quoted_args.join(" "))
                };
                c.arg("-c").arg(shell_cmd);
                c
            } else {
                let mut c = Command::new(&svc.command);
                c.args(effective_args);
                c
            };

            cmd.current_dir(&svc.cwd)
                .env_clear()
                .envs(&spawn_env)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            #[cfg(unix)]
            {
                cmd.process_group(0);
            }

            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    let msg = format!("Failed to spawn '{}': {e}", svc.command);
                    self.logs.push(&svc.id, &svc.name, LogStream::System, &msg);
                    self.set_status_state(&svc.id, ServiceLifecycle::Failed, Some(msg.clone()))
                        .await;
                    self.audit.record(
                        "process",
                        "start_failed",
                        format!("{}: {msg}", svc.name),
                        false,
                    );
                    return Err(DevPanelError::Process(msg));
                }
            };

            let raw_pid = match child.id() {
                Some(pid) if pid > 1 => pid,
                _ => {
                    let _ = child.kill().await;
                    let msg = format!(
                        "Spawned process '{}' did not report a valid PID",
                        svc.command
                    );
                    self.set_status_state(&svc.id, ServiceLifecycle::Failed, Some(msg.clone()))
                        .await;
                    return Err(DevPanelError::Process(msg));
                }
            };
            let identity = capture_process_identity(raw_pid).unwrap_or(ProcessIdentity {
                pid: raw_pid,
                pgid: raw_pid,
                uid: nix::unistd::geteuid().as_raw(),
                start_time_sec: 0,
                start_time_usec: 0,
            });

            let started_at = Utc::now();
            let (stop_tx, mut stop_rx) = oneshot::channel::<StopReason>();
            let defaults = self.config.read().await.crash_defaults.clone();
            let policy = svc.restart_policy.unwrap_or(defaults.policy);

            {
                let mut handles = self.handles.lock().await;
                handles.insert(
                    svc.id.clone(),
                    RunningHandle {
                        service_name: svc.name.clone(),
                        identity,
                        stop_tx: Some(stop_tx),
                        intentional_stop: false,
                        lan_was_active: lan_active,
                        original_bind_host: original_bind_host.clone(),
                        restart_policy: policy,
                        service_snapshot: svc.clone(),
                        extra_env: extra_env.clone(),
                    },
                );
            }

            // Persist lease for crash/relaunch safety.
            self.upsert_lease(ProcessLease {
                service_id: svc.id.clone(),
                project_id: svc.project_id.clone(),
                identity,
                command_fingerprint: fp,
                port: effective_port,
                started_at,
                lan_was_active: lan_active,
                original_bind_host: original_bind_host.clone(),
            })
            .await;

            let running_status = ServiceRuntimeStatus {
                service_id: svc.id.clone(),
                lifecycle: ServiceLifecycle::Running,
                identity: Some(identity),
                started_at: Some(started_at),
                exit_code: None,
                last_error: None,
                cpu_percent: 0.0,
                rss_bytes: 0,
                child_count: 0,
                restart_count: self
                    .restart_attempts
                    .lock()
                    .await
                    .get(&svc.id)
                    .copied()
                    .unwrap_or(0),
                probe_healthy: None,
                probe_detail: None,
                lan_active,
                lan_url: lan_url.clone(),
                active_url: lan_url
                    .or_else(|| effective_override_url.map(str::to_string))
                    .or_else(|| svc.browser_url()),
                active_port: effective_port,
            };
            self.statuses
                .write()
                .await
                .insert(svc.id.clone(), running_status.clone());
            let _ = self
                .events_tx
                .try_send(SupervisorEvent::StatusChanged(running_status));

            self.logs.push(
                &svc.id,
                &svc.name,
                LogStream::System,
                &format!(
                    "Started '{}' (pid={}, pgid={})",
                    svc.display_command(),
                    identity.pid,
                    identity.pgid
                ),
            );
            self.audit.record(
                "process",
                "start",
                format!("{} (pid={})", svc.name, identity.pid),
                true,
            );

            // 7. Spawn non-blocking stdout & stderr readers (lossy UTF-8 so binary output never kills log streaming).
            if let Some(stdout) = child.stdout.take() {
                let logs = self.logs.clone();
                let sid = svc.id.clone();
                let sname = svc.name.clone();
                let tx = self.events_tx.clone();
                tokio::spawn(async move {
                    spawn_lossy_line_reader(stdout, move |line| {
                        logs.push(&sid, &sname, LogStream::Stdout, &line);
                        let _ = tx.try_send(SupervisorEvent::LogLine {
                            service_id: sid.clone(),
                            stream: LogStream::Stdout,
                        });
                    })
                    .await;
                });
            }
            if let Some(stderr) = child.stderr.take() {
                let logs = self.logs.clone();
                let sid = svc.id.clone();
                let sname = svc.name.clone();
                let tx = self.events_tx.clone();
                tokio::spawn(async move {
                    spawn_lossy_line_reader(stderr, move |line| {
                        logs.push(&sid, &sname, LogStream::Stderr, &line);
                        let _ = tx.try_send(SupervisorEvent::LogLine {
                            service_id: sid.clone(),
                            stream: LogStream::Stderr,
                        });
                    })
                    .await;
                });
            }

            // 8. Monitor child lifecycle, graceful shutdown, orphan cleanup, and crash recovery.
            let sup = self.clone();
            let sid = svc.id.clone();
            let sname = svc.name.clone();
            let base_env_cloned = base_env.clone();
            let started_instant = std::time::Instant::now();

            tokio::spawn(async move {
                let mut detached = false;
                let mut exit_code: Option<i32> = None;

                tokio::select! {
                    res = child.wait() => {
                        if let Ok(status) = res {
                            exit_code = status.code();
                        }
                    }
                    reason = &mut stop_rx => {
                        match reason {
                            Ok(StopReason::Detach) => {
                                detached = true;
                            }
                            Ok(StopReason::UserStop) | Err(_) => {
                                let grace = sup.config.read().await.stop_grace_period;
                                exit_code = sup.terminate_tree(&mut child, &identity, &sid, &sname, grace).await;
                            }
                        }
                    }
                }

                if detached {
                    sup.logs.push(
                        &sid,
                        &sname,
                        LogStream::System,
                        "Detached — service left running in background",
                    );
                    sup.handles.lock().await.remove(&sid);
                    return;
                }

                // Capture handle metadata before removing it.
                let removed = sup.handles.lock().await.remove(&sid);
                sup.remove_lease(&sid).await;

                let intentional = removed.as_ref().is_some_and(|h| h.intentional_stop);
                if let Some(ref h) = removed
                    && h.lan_was_active
                {
                    let _ = sup.events_tx.try_send(SupervisorEvent::LanRestoreNeeded {
                        service_id: sid.clone(),
                        original_bind_host: h.original_bind_host.clone(),
                    });
                }

                let clean_exit = exit_code == Some(0);
                let final_lifecycle = if intentional || clean_exit {
                    ServiceLifecycle::Stopped
                } else {
                    ServiceLifecycle::Crashed
                };

                let mut st = sup.status(&sid).await;
                st.lifecycle = final_lifecycle.clone();
                st.identity = None;
                st.exit_code = exit_code;
                st.cpu_percent = 0.0;
                st.rss_bytes = 0;
                st.child_count = 0;
                st.lan_active = false;
                st.lan_url = None;
                if final_lifecycle == ServiceLifecycle::Crashed {
                    st.last_error = Some(match exit_code {
                        Some(c) => format!("Exited unexpectedly with code {c}"),
                        None => "Terminated by signal".into(),
                    });
                }
                sup.statuses.write().await.insert(sid.clone(), st.clone());
                let _ = sup.events_tx.try_send(SupervisorEvent::StatusChanged(st));

                sup.logs.push(
                    &sid,
                    &sname,
                    LogStream::System,
                    &format!(
                        "Process exited (status={}, intentional={intentional})",
                        exit_code
                            .map(|c| c.to_string())
                            .unwrap_or_else(|| "signal".into())
                    ),
                );

                // Automatic crash recovery with exponential backoff and retry limit.
                if !intentional && let Some(handle) = removed {
                    let defaults = sup.config.read().await.crash_defaults.clone();
                    let should_restart = match handle.restart_policy {
                        RestartPolicy::Disabled => false,
                        RestartPolicy::OnFailure => !clean_exit,
                        RestartPolicy::Always => true,
                    };
                    if should_restart {
                        let uptime = started_instant.elapsed();
                        let attempt = {
                            let mut map = sup.restart_attempts.lock().await;
                            if uptime.as_secs() >= defaults.healthy_reset_secs {
                                map.insert(sid.clone(), 1);
                                1
                            } else {
                                let next = map.get(&sid).copied().unwrap_or(0) + 1;
                                map.insert(sid.clone(), next);
                                next
                            }
                        };
                        if attempt <= defaults.max_retries {
                            let my_gen = {
                                let mut gens = sup.restart_gen.lock().await;
                                let g = gens.get(&sid).copied().unwrap_or(0);
                                gens.entry(sid.clone()).or_insert(g);
                                g
                            };
                            let delay_ms = ((defaults.initial_delay_ms as f64)
                                * defaults.multiplier.powi((attempt - 1) as i32))
                            .min(defaults.max_delay_ms as f64)
                                as u64;
                            sup.logs.push(
                                &sid,
                                &sname,
                                LogStream::System,
                                &format!(
                                    "Crash recovery: restarting in {delay_ms}ms (attempt {attempt}/{})",
                                    defaults.max_retries
                                ),
                            );
                            sup.audit.record(
                                "crash_recovery",
                                "schedule_restart",
                                format!(
                                    "{sname} attempt {attempt}/{} in {delay_ms}ms",
                                    defaults.max_retries
                                ),
                                true,
                            );
                            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                            // Re-check user didn't stop, delete, edit, or restart the service during backoff.
                            let current_gen =
                                sup.restart_gen.lock().await.get(&sid).copied().unwrap_or(0);
                            if current_gen == my_gen && !sup.is_running(&sid).await {
                                // Never silently re-expose a LAN-bound snapshot on crash recovery.
                                if handle.lan_was_active {
                                    sup.logs.push(
                                        &sid,
                                        &sname,
                                        LogStream::System,
                                        "Skipped automatic restart of LAN-exposed service; restart manually to restore localhost.",
                                    );
                                } else {
                                    let _ = sup
                                        .start_service(
                                            &handle.service_snapshot,
                                            &base_env_cloned,
                                            &handle.extra_env,
                                            false,
                                            None,
                                            None,
                                            true,
                                        )
                                        .await;
                                }
                            }
                        } else {
                            sup.logs.push(
                                &sid,
                                &sname,
                                LogStream::System,
                                &format!(
                                    "Crash recovery stopped after {} retries",
                                    defaults.max_retries
                                ),
                            );
                            sup.set_status_state(
                                &sid,
                                ServiceLifecycle::Failed,
                                Some(format!(
                                    "Exceeded max restart retries ({})",
                                    defaults.max_retries
                                )),
                            )
                            .await;
                        }
                    }
                }
            });

            Ok(identity)
        })
    }

    /// Gracefully stops a managed service (including re-attached services) with PGID escalation
    /// and descendant orphan cleanup.
    pub async fn stop_service(&self, service_id: &str) -> Result<()> {
        self.cancel_pending_restart(service_id).await;
        let (stop_tx, identity, name, lan_was_active, original_bind_host) = {
            let mut handles = self.handles.lock().await;
            let Some(handle) = handles.get_mut(service_id) else {
                // Already stopped.
                self.remove_lease(service_id).await;
                self.set_status_state(service_id, ServiceLifecycle::Stopped, None)
                    .await;
                return Ok(());
            };
            handle.intentional_stop = true;
            (
                handle.stop_tx.take(),
                handle.identity,
                handle.service_name.clone(),
                handle.lan_was_active,
                handle.original_bind_host.clone(),
            )
        };

        self.set_status_state(service_id, ServiceLifecycle::Stopping, None)
            .await;

        if let Some(tx) = stop_tx {
            let _ = tx.send(StopReason::UserStop);
            // Wait briefly for monitor task to complete cleanup.
            let deadline = tokio::time::Instant::now()
                + self.config.read().await.stop_grace_period
                + Duration::from_secs(2);
            while tokio::time::Instant::now() < deadline {
                if !self.handles.lock().await.contains_key(service_id) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        } else {
            // Re-attached service without in-process Child handle: stop directly via safe libproc check.
            let grace = self.config.read().await.stop_grace_period;
            self.terminate_detached_identity(&identity, service_id, &name, grace)
                .await?;
            self.handles.lock().await.remove(service_id);
            self.remove_lease(service_id).await;
            if lan_was_active {
                let _ = self.events_tx.try_send(SupervisorEvent::LanRestoreNeeded {
                    service_id: service_id.to_string(),
                    original_bind_host,
                });
            }
            self.set_status_state(service_id, ServiceLifecycle::Stopped, None)
                .await;
        }

        self.audit.record(
            "process",
            "stop",
            format!("{name} (pid={})", identity.pid),
            true,
        );
        Ok(())
    }

    pub async fn stop_all(&self) {
        let ids: Vec<String> = self.handles.lock().await.keys().cloned().collect();
        for id in ids {
            let _ = self.stop_service(&id).await;
        }
    }

    /// Detaches all currently supervised services while preserving `state.json` leases so the
    /// next launch can safely re-attach to them.
    pub async fn detach_all(&self) -> Vec<String> {
        let mut detached_ids = Vec::new();
        let mut handles = self.handles.lock().await;
        for (id, handle) in handles.iter_mut() {
            handle.intentional_stop = true;
            if let Some(tx) = handle.stop_tx.take() {
                let _ = tx.send(StopReason::Detach);
            }
            detached_ids.push(id.clone());
        }
        handles.clear();
        detached_ids
    }

    /// Samples tree-wide CPU% and RSS memory for every active managed service.
    pub async fn sample_metrics(&self) -> Vec<ServiceRuntimeStatus> {
        let active: Vec<(String, ProcessIdentity)> = self
            .handles
            .lock()
            .await
            .iter()
            .map(|(k, v)| (k.clone(), v.identity))
            .collect();

        if active.is_empty() {
            return Vec::new();
        }

        let mut sys = self.sysinfo.lock().await;
        sys.refresh_processes(ProcessesToUpdate::All, true);

        let mut updates = Vec::new();
        for (service_id, identity) in active {
            if !is_same_process(&identity) {
                continue;
            }
            let descendants = collect_descendant_pids(identity.pid);
            let mut total_cpu = 0.0f32;
            let mut total_rss = 0u64;

            for pid in std::iter::once(identity.pid).chain(descendants.iter().copied()) {
                if let Some(proc_info) = sys.process(SysPid::from_u32(pid)) {
                    total_cpu += proc_info.cpu_usage();
                    total_rss = total_rss.saturating_add(proc_info.memory());
                }
            }

            let mut statuses = self.statuses.write().await;
            if let Some(st) = statuses.get_mut(&service_id) {
                st.cpu_percent = total_cpu;
                st.rss_bytes = total_rss;
                st.child_count = descendants.len();
                updates.push(st.clone());
            }
        }
        updates
    }

    async fn terminate_tree(
        &self,
        child: &mut tokio::process::Child,
        identity: &ProcessIdentity,
        service_id: &str,
        service_name: &str,
        grace: Duration,
    ) -> Option<i32> {
        // Snapshot verified descendants before sending SIGTERM.
        let descendants: Vec<(u32, ProcessIdentity)> = collect_descendant_pids(identity.pid)
            .into_iter()
            .filter_map(|p| capture_process_identity(p).map(|id| (p, id)))
            .collect();

        if let Err(e) = signal_process_group_safe(identity, Signal::SIGTERM) {
            self.logs.push(
                service_id,
                service_name,
                LogStream::System,
                &format!("Safe SIGTERM skipped: {e}"),
            );
            return child.try_wait().ok().flatten().and_then(|s| s.code());
        }

        let code = match tokio::time::timeout(grace, child.wait()).await {
            Ok(Ok(status)) => status.code(),
            _ => {
                self.logs.push(
                    service_id,
                    service_name,
                    LogStream::System,
                    "Grace period expired; escalating to SIGKILL on process group",
                );
                let _ = signal_process_group_safe(identity, Signal::SIGKILL);
                signal_descendants_safe(&descendants, Signal::SIGKILL);
                child.wait().await.ok().and_then(|s| s.code())
            }
        };

        // Sweep any surviving orphan descendants (verified by UID + start time).
        signal_descendants_safe(&descendants, Signal::SIGTERM);
        tokio::time::sleep(Duration::from_millis(80)).await;
        signal_descendants_safe(&descendants, Signal::SIGKILL);
        code
    }

    async fn terminate_detached_identity(
        &self,
        identity: &ProcessIdentity,
        service_id: &str,
        service_name: &str,
        grace: Duration,
    ) -> Result<()> {
        let descendants: Vec<(u32, ProcessIdentity)> = collect_descendant_pids(identity.pid)
            .into_iter()
            .filter_map(|p| capture_process_identity(p).map(|id| (p, id)))
            .collect();

        if !signal_process_group_safe(identity, Signal::SIGTERM)? {
            return Ok(());
        }

        let deadline = tokio::time::Instant::now() + grace;
        while tokio::time::Instant::now() < deadline {
            if !is_same_process(identity) {
                signal_descendants_safe(&descendants, Signal::SIGTERM);
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        self.logs.push(
            service_id,
            service_name,
            LogStream::System,
            "Grace period expired on re-attached process; escalating to SIGKILL",
        );
        let _ = signal_process_group_safe(identity, Signal::SIGKILL);
        signal_descendants_safe(&descendants, Signal::SIGKILL);
        Ok(())
    }

    async fn upsert_lease(&self, lease: ProcessLease) {
        let mut state = self.store.load_state().unwrap_or_default();
        state.leases.insert(lease.service_id.clone(), lease);
        state.last_updated = Utc::now();
        let _ = self.store.save_state(&state);
    }

    async fn remove_lease(&self, service_id: &str) {
        let mut state = self.store.load_state().unwrap_or_default();
        if state.leases.remove(service_id).is_some() {
            state.last_updated = Utc::now();
            let _ = self.store.save_state(&state);
        }
    }
}

/// Runs approved custom actions with streaming output drawer updates and cancellation.
#[derive(Clone)]
pub struct ActionRunner {
    redactor: Arc<SecretRedactor>,
    audit: AuditLog,
    events_tx: mpsc::Sender<SupervisorEvent>,
    active_cancels: Arc<Mutex<HashMap<String, oneshot::Sender<()>>>>,
}

impl ActionRunner {
    pub fn new(
        redactor: Arc<SecretRedactor>,
        audit: AuditLog,
        events_tx: mpsc::Sender<SupervisorEvent>,
    ) -> Self {
        Self {
            redactor,
            audit,
            events_tx,
            active_cancels: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn run_action(
        &self,
        action: &CustomAction,
        project_id: Option<String>,
        effective_cwd: &Path,
        base_env: &BTreeMap<String, String>,
    ) -> Result<String> {
        ensure_action_approved(action, effective_cwd)?;
        validate_argv(&action.command, &action.args)?;
        let cmd_display = if action.args.is_empty() {
            action.command.clone()
        } else {
            format!("{} {}", action.command, action.args.join(" "))
        };
        enforce_command_allowed(&cmd_display)?;

        let run_id = format!("run-{}", Uuid::new_v4().simple());
        let mut exec = ActionExecution {
            run_id: run_id.clone(),
            action_id: action.id.clone(),
            action_name: action.name.clone(),
            project_id,
            command_display: self.redactor.redact(&cmd_display),
            status: ActionStatus::Running,
            started_at: Utc::now(),
            finished_at: None,
            exit_code: None,
            output_lines: Vec::new(),
        };
        let _ = self
            .events_tx
            .try_send(SupervisorEvent::ActionUpdated(exec.clone()));

        let mut env = base_env.clone();
        for (k, v) in &action.env {
            if crate::security::env_file::is_secret_key(k) {
                self.redactor.register_secret(v.clone());
            }
            env.insert(k.clone(), v.clone());
        }

        let mut cmd = if action.use_shell {
            let mut c = Command::new("/bin/sh");
            c.arg("-c").arg(&cmd_display);
            c
        } else {
            let mut c = Command::new(&action.command);
            c.args(&action.args);
            c
        };
        cmd.current_dir(effective_cwd)
            .env_clear()
            .envs(&env)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        cmd.process_group(0);

        let mut child = cmd.spawn().map_err(|e| {
            DevPanelError::Process(format!("Failed to launch action '{}': {e}", action.name))
        })?;
        let identity = child.id().and_then(capture_process_identity);
        let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();
        self.active_cancels
            .lock()
            .await
            .insert(run_id.clone(), cancel_tx);

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let runner = self.clone();
        let run_id_clone = run_id.clone();
        let act_name = action.name.clone();

        tokio::spawn(async move {
            let (line_tx, mut line_rx) = mpsc::channel::<(LogStream, String)>(256);
            if let Some(out) = stdout {
                let tx = line_tx.clone();
                tokio::spawn(async move {
                    spawn_lossy_line_reader(out, move |l| {
                        let _ = tx.try_send((LogStream::Stdout, l));
                    })
                    .await;
                });
            }
            if let Some(err) = stderr {
                let tx = line_tx.clone();
                tokio::spawn(async move {
                    spawn_lossy_line_reader(err, move |l| {
                        let _ = tx.try_send((LogStream::Stderr, l));
                    })
                    .await;
                });
            }
            drop(line_tx);

            let mut cancelled = false;
            let mut seq = 1u64;
            let mut exit_code: Option<i32> = None;

            loop {
                tokio::select! {
                    maybe_line = line_rx.recv() => {
                        match maybe_line {
                            Some((stream, raw)) => {
                                let safe = runner.redactor.redact(&raw);
                                let (spans, plain) = crate::process::logs::parse_ansi_line(&safe);
                                if exec.output_lines.len() >= 1_000 {
                                    exec.output_lines.remove(0);
                                }
                                exec.output_lines.push(crate::models::LogEntry {
                                    seq,
                                    timestamp: Utc::now(),
                                    service_id: run_id_clone.clone(),
                                    service_name: act_name.clone(),
                                    stream,
                                    plain,
                                    spans,
                                });
                                seq += 1;
                                let _ = runner.events_tx.try_send(SupervisorEvent::ActionUpdated(exec.clone()));
                            }
                            None => break,
                        }
                    }
                    _ = &mut cancel_rx => {
                        cancelled = true;
                        if let Some(ref ident) = identity {
                            let _ = signal_process_group_safe(ident, Signal::SIGTERM);
                            tokio::time::sleep(Duration::from_millis(500)).await;
                            let _ = signal_process_group_safe(ident, Signal::SIGKILL);
                        } else {
                            let _ = child.kill().await;
                        }
                        break;
                    }
                }
            }

            if let Ok(status) = child.wait().await {
                exit_code = status.code();
            }

            runner.active_cancels.lock().await.remove(&run_id_clone);
            exec.finished_at = Some(Utc::now());
            exec.exit_code = exit_code;
            exec.status = if cancelled {
                ActionStatus::Cancelled
            } else if exit_code == Some(0) {
                ActionStatus::Succeeded
            } else {
                ActionStatus::Failed
            };
            runner.audit.record(
                "action",
                "finished",
                format!("{act_name} status={:?} exit={exit_code:?}", exec.status),
                exec.status == ActionStatus::Succeeded,
            );
            let _ = runner
                .events_tx
                .try_send(SupervisorEvent::ActionUpdated(exec));
        });

        Ok(run_id)
    }

    pub async fn cancel(&self, run_id: &str) -> bool {
        if let Some(tx) = self.active_cancels.lock().await.remove(run_id) {
            let _ = tx.send(());
            true
        } else {
            false
        }
    }
}

/// Reads newline-delimited byte streams using lossy UTF-8 decoding with a 64 KiB line cap,
/// so binary or invalid UTF-8 output never kills the log reader loop.
async fn spawn_lossy_line_reader<R, F>(reader: R, mut on_line: F)
where
    R: tokio::io::AsyncRead + Unpin,
    F: FnMut(String),
{
    use tokio::io::AsyncBufReadExt;
    const MAX_LINE_BYTES: usize = 64 * 1024;
    let mut buf_reader = BufReader::new(reader);
    let mut buf = Vec::with_capacity(512);
    loop {
        buf.clear();
        match buf_reader.read_until(b'\n', &mut buf).await {
            Ok(0) => break,
            Ok(_) => {
                while matches!(buf.last(), Some(b'\n' | b'\r')) {
                    buf.pop();
                }
                if buf.len() > MAX_LINE_BYTES {
                    buf.truncate(MAX_LINE_BYTES);
                }
                on_line(String::from_utf8_lossy(&buf).into_owned());
            }
            Err(_) => break,
        }
    }
}
