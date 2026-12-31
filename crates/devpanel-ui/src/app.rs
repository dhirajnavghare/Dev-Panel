use crate::app_menu::{AppMenuAction, AppMenuBar, init_menu_event_channel};
use crate::design_system::{
    Icon, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_CAPTION, TEXT_META, TEXT_SECTION, TEXT_TITLE,
    draw_icon, icon_button, nav_item, secondary_button,
};
use crate::hotkeys::{ClipboardWatcher, GlobalHotkeyBridge};
use crate::modals;
use crate::onboarding;
use crate::theme::{Palette, apply_theme, install_macos_fonts, spans_to_layout_job};
use crate::tray::{TrayAction, TrayController};
use crate::views_files::FileExplorerState;
use crate::views_monitor::MonitorState;
use crate::views_productivity::{AppsState, ClipboardUiState, LauncherState, WorkspacesState};
use crate::views_utilities::UtilitiesState;
use crate::{
    views_files, views_monitor, views_overview, views_productivity, views_services, views_settings,
    views_utilities,
};
use devpanel_core::clipboard::{ClipboardSettings, ClipboardStore};
use devpanel_core::history::{DiscoveredProject, HistoryScanReport};
use devpanel_core::lan::{LanActivationPlan, QrMatrix};
use devpanel_core::models::{
    ActionExecution, ActionStatus, CommandSource, EnvEntryView, LogEntry, LogStream, Project,
    RestartPolicy, ServiceLifecycle, SystemServiceKind, ThemeMode,
};
use devpanel_core::process::LogQuery;
use devpanel_core::runtime::{EngineCommand, EngineEvent, EngineHandle, EngineSnapshot};
use devpanel_core::shortcuts::ShortcutAction;
use devpanel_core::system::{PortAvailability, PortListener};
use egui::{Align, Color32, CornerRadius, Layout, Margin, RichText, Stroke};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;
use tokio::sync::mpsc::Receiver;

/// Unified navigation covering all core DevPanel modules and productivity tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavView {
    Overview,
    Files,
    Projects,
    Services,
    Workspaces,
    Processes,
    Ports,
    Apps,
    Clipboard,
    Environment,
    Storage,
    FileUtils,
    SystemUtils,
    Activity,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectsTab {
    Workspace,
    Discover,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServicesTab {
    ProjectServices,
    SystemAndDocker,
    LiveLogs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityTab {
    Events,
    HealthDoctor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    General,
    Appearance,
    Shortcuts,
    Permissions,
    Environment,
    Runtimes,
    Notifications,
    SecurityPrivacy,
    McpIntegration,
    Updates,
    Advanced,
    About,
}

pub enum UpdateBgEvent {
    CheckDone(
        Result<devpanel_core::updater::UpdateCheckOutcome, String>,
        bool,
    ),
    Progress(String, f32),
    StageDone(Result<devpanel_core::updater::StagedUpdate, String>),
}

#[derive(Default)]
pub struct UpdateUiState {
    pub rx: Option<std::sync::mpsc::Receiver<UpdateBgEvent>>,
    pub checking: bool,
    pub downloading: bool,
    pub progress: f32,
    pub progress_label: String,
    pub auto_checked: bool,
    pub latest_status: String,
    pub signing_unconfigured: bool,
    pub available: Option<devpanel_core::updater::VerifiedUpdate>,
    pub staged: Option<devpanel_core::updater::StagedUpdate>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawerTab {
    ServiceLogs,
    ActionOutput,
}

#[derive(Debug, Clone)]
pub struct ToastItem {
    pub message: String,
    pub is_error: bool,
    pub created: Instant,
}

#[derive(Debug, Clone)]
pub struct ServiceEditorState {
    pub is_new: bool,
    pub project_id: String,
    pub service_id: String,
    pub name: String,
    pub command: String,
    pub args_text: String,
    pub use_shell: bool,
    pub cwd: String,
    pub port_text: String,
    pub url: String,
    pub env_text: String,
    pub env_file: String,
    pub depends_on: BTreeSet<String>,
    pub probe_kind: ProbeKindChoice,
    pub probe_target: String,
    pub restart_policy: RestartPolicy,
    pub approve_on_save: bool,
    pub source: CommandSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeKindChoice {
    None,
    Tcp,
    Http,
}

#[derive(Debug, Clone)]
pub struct ActionEditorState {
    pub project_id: String,
    pub id: String,
    pub name: String,
    pub description: String,
    pub command: String,
    pub args_text: String,
    pub use_shell: bool,
    pub approve_on_save: bool,
}

#[derive(Debug, Clone)]
pub struct SystemServiceEditorState {
    pub name: String,
    pub kind: SystemServiceKind,
    pub launchd_label: String,
    pub brew_formula: String,
    pub plist_path: String,
    pub port_text: String,
    pub url: String,
    pub probe_url: String,
}

#[derive(Debug, Clone)]
pub struct LanConfirmState {
    pub service_id: String,
    pub service_name: String,
    pub port: u16,
    pub lan_ip: String,
    pub active_plan: Option<LanActivationPlan>,
    pub qr: Option<QrMatrix>,
}

#[derive(Debug, Clone)]
pub struct ConflictModalState {
    pub listener: PortListener,
    pub conflicting_service_id: Option<String>,
    pub suggested_port: Option<u16>,
    pub confirmed_stop: bool,
}

#[derive(Debug, Clone)]
pub enum ConfirmDelete {
    Project {
        id: String,
        name: String,
    },
    Service {
        project_id: String,
        service_id: String,
        name: String,
    },
}

pub struct DevPanelApp {
    pub engine: EngineHandle,
    events: Receiver<EngineEvent>,
    app_menu: Option<AppMenuBar>,
    menu_rx: std::sync::mpsc::Receiver<muda::MenuEvent>,
    tray: Option<TrayController>,
    pub snap: Option<EngineSnapshot>,

    // Primary & secondary navigation
    pub active_view: NavView,
    pub projects_tab: ProjectsTab,
    pub services_tab: ServicesTab,
    pub activity_tab: ActivityTab,
    pub settings_section: SettingsSection,

    pub selected_project_id: Option<String>,
    pub project_search: String,
    pub project_group_filter: Option<String>,
    pub service_search: String,
    pub new_profile_service_filter: String,
    pub service_status_filter: ServiceFilterMode,

    // Logs & Output Drawer
    pub sidebar_collapsed: bool,
    pub drawer_open: bool,
    pub drawer_tab: DrawerTab,
    pub drawer_service_id: Option<String>,
    pub drawer_search: String,
    pub drawer_stream_filter: Option<LogStream>,
    pub drawer_auto_scroll: bool,
    pub drawer_logs: Vec<LogEntry>,
    pub merged_logs: Vec<LogEntry>,
    pub workbench_logs: Vec<LogEntry>,
    pub expo_qr_show_http: bool,
    pub expo_info_cache: BTreeMap<String, Option<devpanel_core::expo::ExpoProjectInfo>>,
    pub workbench_cache: BTreeMap<String, Vec<devpanel_core::stack_workbench::StackWorkbenchInfo>>,
    pub bg_toast_tx: std::sync::mpsc::Sender<(String, bool)>,
    bg_toast_rx: std::sync::mpsc::Receiver<(String, bool)>,
    pub log_search: String,
    pub log_regex: bool,
    pub log_stream_filter: Option<LogStream>,
    pub log_selected_services: BTreeSet<String>,
    pub log_auto_scroll: bool,
    pub action_runs: BTreeMap<String, ActionExecution>,
    pub selected_run_id: Option<String>,
    last_log_poll: Instant,

    // Env Inspector
    pub env_views: BTreeMap<String, Vec<EnvEntryView>>,
    pub revealed_env_keys: BTreeSet<String>,

    // Ports
    pub port_search: String,
    pub port_only_conflicts: bool,
    pub port_check_input: String,
    pub port_check_result: Option<PortAvailability>,

    // History Discovery
    pub history_zsh: bool,
    pub history_bash: bool,
    pub history_sessions: bool,
    pub history_filter_verified_only: bool,
    pub history_report: Option<HistoryScanReport>,
    pub folder_scan_results: Vec<DiscoveredProject>,
    pub selected_history_cmds: BTreeMap<String, BTreeSet<String>>,

    // Security / MCP
    pub reveal_mcp_token: bool,
    pub http_port_draft: String,
    pub last_synced_mcp_port: Option<u16>,

    // Notifications (local UI preferences)
    pub notify_on_crash: bool,
    pub notify_on_approval: bool,
    pub notify_on_port_conflict: bool,

    // Cached macOS Settings states (queried lazily to avoid per-frame IPC/Keychain calls)
    pub cached_login_item: Option<devpanel_core::macos_native::LoginItemState>,
    pub cached_keychain_mcp: Option<bool>,
    pub cached_permissions: Option<(Instant, Vec<devpanel_core::permissions::PermissionStatus>)>,
    pub update_state: UpdateUiState,

    // Micro-interactions & Loading
    pub busy_label: Option<(String, Instant)>,
    pub copied_key: Option<(String, Instant)>,

    // Modals & Overlays
    pub cmd_palette_open: bool,
    pub cmd_palette_query: String,
    pub cmd_palette_idx: usize,
    pub cmd_palette_focus_pending: bool,
    pub onboarding_step: usize,
    pub onboarding_force_open: bool,
    pub quit_modal_open: bool,
    pub allow_real_close: bool,
    pub window_visible: bool,
    pub service_editor: Option<ServiceEditorState>,
    pub action_editor: Option<ActionEditorState>,
    pub sys_service_editor: Option<SystemServiceEditorState>,
    pub lan_modal: Option<LanConfirmState>,
    pub conflict_modal: Option<ConflictModalState>,
    pub confirm_delete: Option<ConfirmDelete>,
    pub group_modal_open: bool,
    pub new_group_name: String,
    pub profile_modal_open: bool,
    pub new_profile_name: String,
    pub new_profile_desc: String,
    pub new_profile_services: BTreeSet<String>,

    // Notifications & Theme
    pub toasts: Vec<ToastItem>,
    pub applied_dark: Option<bool>,

    // Unified Control Center modules
    pub explorer: FileExplorerState,
    pub apps_state: AppsState,
    pub workspaces_state: WorkspacesState,
    pub launcher: LauncherState,
    pub clipboard_ui: ClipboardUiState,
    pub clipboard_store: ClipboardStore,
    pub clipboard_watcher: ClipboardWatcher,
    pub monitor_state: MonitorState,
    pub utils_state: UtilitiesState,
    hotkey_bridge: Option<GlobalHotkeyBridge>,
    hotkeys_initialized: bool,
    clipboard_loaded: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceFilterMode {
    All,
    Running,
    NeedsAttention,
    Stopped,
}

impl DevPanelApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        engine: EngineHandle,
        events: Receiver<EngineEvent>,
    ) -> Self {
        install_macos_fonts(&cc.egui_ctx);
        let (bg_toast_tx, bg_toast_rx) = std::sync::mpsc::channel();
        let menu_rx = init_menu_event_channel(cc.egui_ctx.clone());
        let app_menu = AppMenuBar::init();
        let tray = TrayController::init(cc.egui_ctx.clone());
        let initial_dark = cc
            .egui_ctx
            .input(|i| !matches!(i.raw.system_theme, Some(egui::Theme::Light)));
        let p = Palette::from_dark(initial_dark);
        apply_theme(&cc.egui_ctx, &p, ThemeMode::System);

        Self {
            engine,
            events,
            app_menu,
            menu_rx,
            tray,
            snap: None,
            active_view: NavView::Overview,
            projects_tab: ProjectsTab::Workspace,
            services_tab: ServicesTab::ProjectServices,
            activity_tab: ActivityTab::Events,
            settings_section: SettingsSection::General,
            selected_project_id: None,
            project_search: String::new(),
            project_group_filter: None,
            service_search: String::new(),
            new_profile_service_filter: String::new(),
            service_status_filter: ServiceFilterMode::All,
            sidebar_collapsed: false,
            drawer_open: false,
            drawer_tab: DrawerTab::ServiceLogs,
            drawer_service_id: None,
            drawer_search: String::new(),
            drawer_stream_filter: None,
            drawer_auto_scroll: true,
            drawer_logs: Vec::new(),
            merged_logs: Vec::new(),
            workbench_logs: Vec::new(),
            expo_qr_show_http: false,
            expo_info_cache: BTreeMap::new(),
            workbench_cache: BTreeMap::new(),
            bg_toast_tx,
            bg_toast_rx,
            log_search: String::new(),
            log_regex: false,
            log_stream_filter: None,
            log_selected_services: BTreeSet::new(),
            log_auto_scroll: true,
            action_runs: BTreeMap::new(),
            selected_run_id: None,
            last_log_poll: Instant::now(),
            env_views: BTreeMap::new(),
            revealed_env_keys: BTreeSet::new(),
            port_search: String::new(),
            port_only_conflicts: false,
            port_check_input: "3000".into(),
            port_check_result: None,
            history_zsh: true,
            history_bash: true,
            history_sessions: false,
            history_filter_verified_only: false,
            history_report: None,
            folder_scan_results: Vec::new(),
            selected_history_cmds: BTreeMap::new(),
            reveal_mcp_token: false,
            http_port_draft: "39742".into(),
            last_synced_mcp_port: None,
            notify_on_crash: true,
            notify_on_approval: true,
            notify_on_port_conflict: true,
            cached_login_item: None,
            cached_keychain_mcp: None,
            cached_permissions: None,
            update_state: UpdateUiState::default(),
            busy_label: None,
            copied_key: None,
            cmd_palette_open: false,
            cmd_palette_query: String::new(),
            cmd_palette_idx: 0,
            cmd_palette_focus_pending: false,
            onboarding_step: 0,
            onboarding_force_open: false,
            quit_modal_open: false,
            allow_real_close: false,
            window_visible: true,
            service_editor: None,
            action_editor: None,
            sys_service_editor: None,
            lan_modal: None,
            conflict_modal: None,
            confirm_delete: None,
            group_modal_open: false,
            new_group_name: String::new(),
            profile_modal_open: false,
            new_profile_name: String::new(),
            new_profile_desc: String::new(),
            new_profile_services: BTreeSet::new(),
            toasts: Vec::new(),
            applied_dark: Some(initial_dark),
            explorer: FileExplorerState::default(),
            apps_state: AppsState::default(),
            workspaces_state: WorkspacesState::default(),
            launcher: LauncherState::default(),
            clipboard_ui: ClipboardUiState::default(),
            clipboard_store: ClipboardStore::new(ClipboardSettings::default()),
            clipboard_watcher: ClipboardWatcher::new(),
            monitor_state: MonitorState::default(),
            utils_state: UtilitiesState::default(),
            hotkey_bridge: None,
            hotkeys_initialized: false,
            clipboard_loaded: false,
        }
    }

    pub fn push_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toasts.push(ToastItem {
            message: msg.into(),
            is_error,
            created: Instant::now(),
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    pub fn copy_with_feedback(
        &mut self,
        ctx: &egui::Context,
        key: &str,
        text: String,
        toast: &str,
    ) {
        ctx.copy_text(text);
        self.copied_key = Some((key.to_string(), Instant::now()));
        self.push_toast(toast, false);
    }

    pub fn is_recently_copied(&self, key: &str) -> bool {
        self.copied_key
            .as_ref()
            .is_some_and(|(k, ts)| k == key && ts.elapsed().as_secs_f32() < 2.0)
    }

    pub fn set_busy(&mut self, label: &str) {
        self.busy_label = Some((label.to_string(), Instant::now()));
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        let system_dark = ctx.input(|i| !matches!(i.raw.system_theme, Some(egui::Theme::Light)));
        while let Ok(ev) = self.events.try_recv() {
            match ev {
                EngineEvent::Snapshot(snap) => {
                    let palette = Palette::resolve(snap.config.general.theme, system_dark);
                    if self.applied_dark != Some(palette.dark) {
                        apply_theme(ctx, &palette, snap.config.general.theme);
                        self.applied_dark = Some(palette.dark);
                    }
                    // Only sync http_port_draft when the saved config value actually changes,
                    // so mid-typing edits aren't clobbered by periodic snapshots.
                    if self.last_synced_mcp_port != Some(snap.config.mcp.http_port) {
                        self.http_port_draft = snap.config.mcp.http_port.to_string();
                        self.last_synced_mcp_port = Some(snap.config.mcp.http_port);
                    }
                    let prev_sel = self.selected_project_id.clone();
                    if self.selected_project_id.is_none()
                        || !snap
                            .projects
                            .iter()
                            .any(|p| Some(&p.id) == self.selected_project_id.as_ref())
                    {
                        self.selected_project_id = snap.projects.first().map(|p| p.id.clone());
                    }
                    if self.selected_project_id != prev_sel {
                        self.workbench_logs.clear();
                    }
                    // Clear stale metadata caches whenever project/service counts or names change.
                    self.workbench_cache
                        .retain(|pid, _| snap.projects.iter().any(|p| &p.id == pid));
                    self.expo_info_cache
                        .retain(|pid, _| snap.projects.iter().any(|p| &p.id == pid));
                    if let Some(ref mut tray) = self.tray {
                        tray.sync_menu(&snap.projects, &snap.statuses);
                    }
                    self.snap = Some(*snap);
                    self.busy_label = None;
                }
                EngineEvent::LogBatch { tag, entries } => {
                    if tag == "drawer" {
                        self.drawer_logs = entries;
                    } else if tag == "merged" {
                        self.merged_logs = entries;
                    } else if tag == "workbench" {
                        self.workbench_logs = entries;
                    }
                }
                EngineEvent::ActionUpdated(exec) => {
                    let id = exec.run_id.clone();
                    self.action_runs.insert(id.clone(), exec);
                    self.selected_run_id = Some(id);
                    self.drawer_open = true;
                    self.drawer_tab = DrawerTab::ActionOutput;
                }
                EngineEvent::EnvLoaded {
                    project_id,
                    entries,
                } => {
                    self.env_views.insert(project_id, entries);
                }
                EngineEvent::PortCheckResult(res) => {
                    self.port_check_result = Some(res);
                }
                EngineEvent::HistoryReport(rep) => {
                    for p in &rep.projects {
                        let safe_ids: BTreeSet<String> = p
                            .suggested_commands
                            .iter()
                            .filter(|c| !c.blocked)
                            .map(|c| c.id.clone())
                            .collect();
                        self.selected_history_cmds
                            .entry(p.id.clone())
                            .or_insert(safe_ids);
                    }
                    self.push_toast(
                        format!(
                            "Found {} project candidate(s) ({} blocked, {} redacted).",
                            rep.projects.len(),
                            rep.blocked_commands_count,
                            rep.redacted_commands_count
                        ),
                        false,
                    );
                    self.history_report = Some(rep);
                    self.busy_label = None;
                }
                EngineEvent::FolderScanResult(items) => {
                    for p in &items {
                        let safe_ids: BTreeSet<String> = p
                            .suggested_commands
                            .iter()
                            .filter(|c| !c.blocked)
                            .map(|c| c.id.clone())
                            .collect();
                        self.selected_history_cmds
                            .entry(p.id.clone())
                            .or_insert(safe_ids);
                    }
                    self.push_toast(format!("Found {} project folder(s).", items.len()), false);
                    self.folder_scan_results = items;
                    self.busy_label = None;
                }
                EngineEvent::LanPlanReady(plan) => {
                    let qr = QrMatrix::generate(&plan.lan_url).ok();
                    if let Some(ref mut lm) = self.lan_modal
                        && lm.service_id == plan.service_id
                    {
                        lm.active_plan = Some(plan);
                        lm.qr = qr;
                    }
                }
                EngineEvent::Toast { message, is_error } => {
                    // Always display direct in-app error toasts; only gate macOS banner alerts on notify_on_crash.
                    if is_error && !self.window_visible && self.notify_on_crash {
                        devpanel_core::macos_native::send_macos_notification(
                            "DevPanel Alert",
                            &message,
                        );
                    }
                    self.push_toast(message, is_error);
                }
                EngineEvent::ShutdownComplete => {
                    self.allow_real_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        self.toasts.retain(|t| {
            let ttl = if t.is_error { 9 } else { 5 };
            t.created.elapsed().as_secs() < ttl
        });
        if let Some((_, ts)) = &self.busy_label
            && ts.elapsed().as_secs() > 15
        {
            self.busy_label = None;
        }
        if let Some((_, ts)) = &self.copied_key
            && ts.elapsed().as_secs() > 3
        {
            self.copied_key = None;
        }
    }

    fn handle_tray_actions(&mut self, ctx: &egui::Context) {
        let mut raw_ids = Vec::new();
        while let Ok(ev) = self.menu_rx.try_recv() {
            raw_ids.push(ev.id.as_ref().to_string());
        }

        let mut tray_actions = Vec::new();
        for id in raw_ids {
            if let Some(menu_act) = AppMenuBar::action_for_id(&id) {
                self.dispatch_app_menu_action(ctx, menu_act);
            } else if let Some(ref tray) = self.tray
                && let Some(ta) = tray.action_for_menu_id(&id)
            {
                tray_actions.push(ta);
            }
        }
        if let Some(ref tray) = self.tray {
            tray_actions.extend(tray.poll_clicks());
        }

        for action in tray_actions {
            match action {
                TrayAction::ShowWindow => {
                    self.window_visible = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayAction::ToggleService(sid) => {
                    let active = self
                        .snap
                        .as_ref()
                        .and_then(|s| s.statuses.get(&sid))
                        .is_some_and(|st| st.lifecycle.is_active());
                    if active {
                        let _ = self
                            .engine
                            .send(EngineCommand::StopService { service_id: sid });
                    } else {
                        let _ = self
                            .engine
                            .send(EngineCommand::StartService { service_id: sid });
                    }
                }
                TrayAction::StartAll => {
                    let _ = self.engine.send(EngineCommand::StartAll);
                }
                TrayAction::StopAll => {
                    let _ = self.engine.send(EngineCommand::StopAll);
                }
                TrayAction::QuitPrompt => {
                    self.window_visible = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    self.request_quit();
                }
            }
        }
    }

    fn dispatch_app_menu_action(&mut self, ctx: &egui::Context, action: AppMenuAction) {
        let reveal_window = |this: &mut Self| {
            this.window_visible = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        };
        match action {
            AppMenuAction::About => {
                reveal_window(self);
                self.active_view = NavView::Settings;
                self.settings_section = SettingsSection::About;
            }
            AppMenuAction::CheckForUpdates => {
                reveal_window(self);
                self.active_view = NavView::Settings;
                self.settings_section = SettingsSection::Updates;
                self.start_update_check(false);
            }
            AppMenuAction::Settings => {
                reveal_window(self);
                self.active_view = NavView::Settings;
            }
            AppMenuAction::QuitPrompt => {
                reveal_window(self);
                self.request_quit();
            }
            AppMenuAction::AddProject => {
                reveal_window(self);
                self.open_folder_picker_add_project();
            }
            AppMenuAction::QuickLauncher => {
                reveal_window(self);
                self.cmd_palette_open = false;
                self.launcher.open = true;
                self.launcher.query.clear();
                self.launcher.selected_idx = 0;
            }
            AppMenuAction::CommandPalette => {
                reveal_window(self);
                self.launcher.open = false;
                self.cmd_palette_open = !self.cmd_palette_open;
                self.cmd_palette_query.clear();
                self.cmd_palette_idx = 0;
                self.cmd_palette_focus_pending = self.cmd_palette_open;
            }
            AppMenuAction::NewFileTab => {
                reveal_window(self);
                self.active_view = NavView::Files;
                let dir = self.explorer.current_dir();
                let id = format!("tab-{}", self.explorer.tabs.len() + 1);
                self.explorer
                    .tabs
                    .push(devpanel_core::files::ExplorerTab::new(id, dir));
                self.explorer.active_tab = self.explorer.tabs.len() - 1;
                self.explorer.dirty = true;
            }
            AppMenuAction::ViewOverview => {
                reveal_window(self);
                self.active_view = NavView::Overview;
            }
            AppMenuAction::ViewProjects => {
                reveal_window(self);
                self.active_view = NavView::Projects;
            }
            AppMenuAction::ViewServices => {
                reveal_window(self);
                self.active_view = NavView::Services;
            }
            AppMenuAction::ViewPorts => {
                reveal_window(self);
                self.active_view = NavView::Ports;
                let _ = self.engine.send(EngineCommand::RefreshPorts);
            }
            AppMenuAction::ViewActivity => {
                reveal_window(self);
                self.active_view = NavView::Activity;
            }
            AppMenuAction::ViewFiles => {
                reveal_window(self);
                self.active_view = NavView::Files;
            }
            AppMenuAction::ViewProcesses => {
                reveal_window(self);
                self.active_view = NavView::Processes;
                self.monitor_state.refresh_processes();
            }
            AppMenuAction::ViewLiveLogs => {
                reveal_window(self);
                self.active_view = NavView::Services;
                self.services_tab = ServicesTab::LiveLogs;
                self.fetch_merged_logs_now();
            }
            AppMenuAction::ViewHealthDoctor => {
                reveal_window(self);
                self.active_view = NavView::Activity;
                self.activity_tab = ActivityTab::HealthDoctor;
                let _ = self.engine.send(EngineCommand::RunDoctor);
            }
            AppMenuAction::ToggleDrawer => {
                reveal_window(self);
                self.drawer_open = !self.drawer_open;
            }
            AppMenuAction::ToggleSidebar => {
                reveal_window(self);
                self.sidebar_collapsed = !self.sidebar_collapsed;
            }
            AppMenuAction::ShowWindow => {
                reveal_window(self);
            }
            AppMenuAction::CloseWindow => {
                let close_to_tray = self
                    .snap
                    .as_ref()
                    .map(|s| s.config.general.close_to_tray)
                    .unwrap_or(true);
                if close_to_tray {
                    self.window_visible = false;
                    self.cmd_palette_open = false;
                    self.launcher.open = false;
                } else {
                    self.request_quit();
                }
            }
            AppMenuAction::StartAll => {
                let _ = self.engine.send(EngineCommand::StartAll);
            }
            AppMenuAction::StopAll => {
                let _ = self.engine.send(EngineCommand::StopAll);
            }
            AppMenuAction::RefreshAll => {
                self.set_busy("Refreshing…");
                let _ = self.engine.send(EngineCommand::RefreshAll);
            }
            AppMenuAction::OpenWebsite => {
                if let Err(e) = devpanel_core::macos_native::open_url("https://dhirajnavghare.com")
                {
                    self.push_toast(e.to_string(), true);
                }
            }
            AppMenuAction::OpenContact => {
                if let Err(e) =
                    devpanel_core::macos_native::open_url("https://dhirajnavghare.com/contact")
                {
                    self.push_toast(e.to_string(), true);
                }
            }
            AppMenuAction::OpenWizard => {
                reveal_window(self);
                self.onboarding_step = 0;
                self.onboarding_force_open = true;
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let has_native_menu = self.app_menu.is_some();
        let mut open_picker = false;
        ctx.input(|i| {
            let cmd = if cfg!(target_os = "macos") {
                i.modifiers.command
            } else {
                i.modifiers.command || i.modifiers.ctrl
            };
            let shift = i.modifiers.shift;
            if i.key_pressed(egui::Key::Escape) {
                if self.cmd_palette_open {
                    self.cmd_palette_open = false;
                } else if self.launcher.open {
                    self.launcher.open = false;
                } else if self.onboarding_force_open {
                    self.onboarding_force_open = false;
                } else if self.lan_modal.is_some() {
                    self.lan_modal = None;
                } else if self.conflict_modal.is_some() {
                    self.conflict_modal = None;
                } else if self.confirm_delete.is_some() {
                    self.confirm_delete = None;
                } else if self.service_editor.is_some() {
                    self.service_editor = None;
                } else if self.action_editor.is_some() {
                    self.action_editor = None;
                } else if self.sys_service_editor.is_some() {
                    self.sys_service_editor = None;
                } else if self.group_modal_open {
                    self.group_modal_open = false;
                    self.new_group_name.clear();
                } else if self.profile_modal_open {
                    self.profile_modal_open = false;
                    self.new_profile_service_filter.clear();
                } else if self.quit_modal_open {
                    self.quit_modal_open = false;
                }
            }
            if cmd && i.key_pressed(egui::Key::Backslash) {
                self.sidebar_collapsed = !self.sidebar_collapsed;
            }
            if cmd && shift && i.key_pressed(egui::Key::L) {
                self.active_view = NavView::Ports;
                let _ = self.engine.send(EngineCommand::RefreshPorts);
            }
            if cmd && shift && i.key_pressed(egui::Key::D) {
                self.active_view = NavView::Overview;
            }
            if cmd && i.key_pressed(egui::Key::Num6) {
                self.active_view = NavView::Settings;
            }
            // Shortcuts bound as native macOS NSMenu accelerators are handled once via
            // AppMenuBar to avoid double-toggling.
            if !has_native_menu {
                if cmd && shift && i.key_pressed(egui::Key::E) {
                    self.active_view = NavView::Files;
                }
                if cmd && shift && i.key_pressed(egui::Key::P) {
                    self.active_view = NavView::Processes;
                    self.monitor_state.refresh_processes();
                }
                if cmd && i.key_pressed(egui::Key::K) {
                    self.launcher.open = false;
                    self.cmd_palette_open = !self.cmd_palette_open;
                    self.cmd_palette_query.clear();
                    self.cmd_palette_idx = 0;
                    self.cmd_palette_focus_pending = self.cmd_palette_open;
                }
                if cmd && i.key_pressed(egui::Key::Num1) {
                    self.active_view = NavView::Overview;
                }
                if cmd && i.key_pressed(egui::Key::Num2) {
                    self.active_view = NavView::Projects;
                }
                if cmd && i.key_pressed(egui::Key::Num3) {
                    self.active_view = NavView::Services;
                }
                if cmd && i.key_pressed(egui::Key::Num4) {
                    self.active_view = NavView::Ports;
                    let _ = self.engine.send(EngineCommand::RefreshPorts);
                }
                if cmd && i.key_pressed(egui::Key::Num5) {
                    self.active_view = NavView::Activity;
                }
                if cmd && i.key_pressed(egui::Key::Comma) {
                    self.active_view = NavView::Settings;
                }
                if cmd && i.key_pressed(egui::Key::O) {
                    open_picker = true;
                }
                if cmd && !shift && i.key_pressed(egui::Key::D) {
                    self.drawer_open = !self.drawer_open;
                }
                if cmd && !shift && i.key_pressed(egui::Key::L) {
                    self.active_view = NavView::Services;
                    self.services_tab = ServicesTab::LiveLogs;
                }
                if cmd && shift && i.key_pressed(egui::Key::H) {
                    self.active_view = NavView::Activity;
                    self.activity_tab = ActivityTab::HealthDoctor;
                    let _ = self.engine.send(EngineCommand::RunDoctor);
                }
                if cmd && i.key_pressed(egui::Key::R) {
                    self.set_busy("Refreshing…");
                    let _ = self.engine.send(EngineCommand::RefreshAll);
                }
                if cmd && i.key_pressed(egui::Key::Q) {
                    self.request_quit();
                }
            }
        });
        if open_picker {
            self.open_folder_picker_add_project();
        }
    }

    fn poll_logs_if_needed(&mut self) {
        if self.last_log_poll.elapsed().as_millis() < 350 {
            return;
        }
        self.last_log_poll = Instant::now();
        if self.drawer_open
            && self.drawer_tab == DrawerTab::ServiceLogs
            && self.drawer_auto_scroll
            && let Some(ref sid) = self.drawer_service_id
        {
            let _ = self.engine.send(EngineCommand::QueryLogs {
                tag: "drawer".into(),
                query: LogQuery {
                    service_ids: Some(vec![sid.clone()]),
                    stream: self.drawer_stream_filter,
                    search: (!self.drawer_search.trim().is_empty())
                        .then(|| self.drawer_search.clone()),
                    limit: 300,
                    ..Default::default()
                },
            });
        }
        if self.active_view == NavView::Services
            && self.services_tab == ServicesTab::LiveLogs
            && self.log_auto_scroll
        {
            self.fetch_merged_logs_now();
        }
        // Poll logs gently for active services in the selected project so every
        // stack workbench (Expo/RN, Next.js, Vite, Laravel, PHP, Spring Boot, Rust, Docker)
        // displays live parsed dev URLs and tunnel URLs.
        if self.active_view == NavView::Projects
            && let Some(ref pid) = self.selected_project_id
            && let Some(ref snap) = self.snap
            && let Some(proj) = snap.projects.iter().find(|p| &p.id == pid)
        {
            let active_ids: Vec<String> = proj
                .services
                .iter()
                .filter(|s| {
                    snap.statuses
                        .get(&s.id)
                        .is_some_and(|st| st.lifecycle.is_active())
                })
                .map(|s| s.id.clone())
                .collect();
            if !active_ids.is_empty() {
                let _ = self.engine.send(EngineCommand::QueryLogs {
                    tag: "workbench".into(),
                    query: LogQuery {
                        service_ids: Some(active_ids),
                        limit: 200,
                        ..Default::default()
                    },
                });
            }
        }
    }

    pub fn fetch_merged_logs_now(&self) {
        let service_ids = if self.log_selected_services.is_empty() {
            None
        } else {
            Some(self.log_selected_services.iter().cloned().collect())
        };
        let _ = self.engine.send(EngineCommand::QueryLogs {
            tag: "merged".into(),
            query: LogQuery {
                service_ids,
                stream: self.log_stream_filter,
                search: (!self.log_search.trim().is_empty()).then(|| self.log_search.clone()),
                use_regex: self.log_regex,
                limit: 500,
                offset: 0,
            },
        });
    }

    pub fn open_folder_picker_add_project(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Select Project Folder")
            .pick_folder()
        {
            self.set_busy("Detecting project…");
            let _ = self.engine.send(EngineCommand::AddProjectFolder { path });
            self.active_view = NavView::Projects;
            self.projects_tab = ProjectsTab::Workspace;
        }
    }

    pub fn request_quit(&mut self) {
        let action = self
            .snap
            .as_ref()
            .map(|s| s.config.general.default_quit_action)
            .unwrap_or(devpanel_core::models::QuitAction::Ask);
        match action {
            devpanel_core::models::QuitAction::StopAll => {
                let _ = self.engine.send(EngineCommand::QuitStopAll);
            }
            devpanel_core::models::QuitAction::Detach => {
                let _ = self.engine.send(EngineCommand::QuitDetach);
            }
            devpanel_core::models::QuitAction::Ask => {
                self.quit_modal_open = true;
            }
        }
    }

    pub fn open_folder_picker_scan(&mut self) -> bool {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Select Workspace Folder to Scan")
            .pick_folder()
        {
            self.set_busy("Scanning folder…");
            let _ = self.engine.send(EngineCommand::ScanFolder { root: path });
            self.active_view = NavView::Projects;
            self.projects_tab = ProjectsTab::Discover;
            true
        } else {
            false
        }
    }

    pub fn start_update_check(&mut self, silent: bool) {
        if self.update_state.rx.is_some() {
            return;
        }
        let channel = self
            .snap
            .as_ref()
            .map(|s| s.config.general.update_channel.clone())
            .unwrap_or_else(|| "stable".to_string());
        let (tx, rx) = std::sync::mpsc::channel();
        self.update_state.rx = Some(rx);
        self.update_state.checking = true;
        self.update_state.last_error = None;
        if !silent {
            self.update_state.latest_status = "Checking GitHub Releases…".into();
        }
        std::thread::spawn(move || {
            let res =
                devpanel_core::updater::check_for_updates(env!("CARGO_PKG_VERSION"), &channel)
                    .map_err(|e| e.to_string());
            let _ = tx.send(UpdateBgEvent::CheckDone(res, silent));
        });
    }

    pub fn start_update_download(&mut self) {
        if self.update_state.rx.is_some() {
            return;
        }
        let Some(upd) = self.update_state.available.clone() else {
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        self.update_state.rx = Some(rx);
        self.update_state.downloading = true;
        self.update_state.progress = 0.05;
        self.update_state.progress_label = "Preparing download…".into();
        self.update_state.last_error = None;
        std::thread::spawn(move || {
            let tx_p = tx.clone();
            let res =
                devpanel_core::updater::download_and_stage_update(&upd, move |label, frac| {
                    let _ = tx_p.send(UpdateBgEvent::Progress(label.to_string(), frac));
                })
                .map_err(|e| e.to_string());
            let _ = tx.send(UpdateBgEvent::StageDone(res));
        });
    }

    fn poll_updates(&mut self) {
        if !self.update_state.auto_checked
            && let Some(ref snap) = self.snap
        {
            self.update_state.auto_checked = true;
            if snap.config.general.auto_check_updates
                && devpanel_core::updater::effective_pubkey_hex().is_some()
            {
                self.start_update_check(true);
            }
        }
        let mut drained = Vec::new();
        if let Some(ref rx) = self.update_state.rx {
            while let Ok(ev) = rx.try_recv() {
                drained.push(ev);
            }
        }
        let mut done = false;
        for ev in drained {
            match ev {
                UpdateBgEvent::Progress(label, frac) => {
                    self.update_state.progress_label = label;
                    self.update_state.progress = frac;
                }
                UpdateBgEvent::CheckDone(res, silent) => {
                    self.update_state.checking = false;
                    done = true;
                    match res {
                        Ok(devpanel_core::updater::UpdateCheckOutcome::UpToDate {
                            latest, ..
                        }) => {
                            self.update_state.signing_unconfigured = false;
                            self.update_state.available = None;
                            self.update_state.latest_status =
                                format!("You're up to date (v{latest}).");
                            if !silent {
                                self.push_toast("DevPanel is up to date.", false);
                            }
                        }
                        Ok(devpanel_core::updater::UpdateCheckOutcome::UpdateAvailable(upd)) => {
                            let v = upd.manifest.version.clone();
                            self.update_state.signing_unconfigured = false;
                            self.update_state.latest_status = format!("Update available: v{v}");
                            self.update_state.available = Some(*upd);
                            self.push_toast(
                                format!("DevPanel v{v} is available (Settings → Updates)."),
                                false,
                            );
                        }
                        Ok(
                            devpanel_core::updater::UpdateCheckOutcome::SigningKeyUnconfigured {
                                ..
                            },
                        ) => {
                            self.update_state.signing_unconfigured = true;
                            self.update_state.latest_status =
                                    "Automatic signed updates are awaiting maintainer key pinning. Use GitHub Releases for manual downloads.".into();
                        }
                        Err(e) => {
                            self.update_state.last_error = Some(e.clone());
                            self.update_state.latest_status = "Update check failed.".into();
                            if !silent {
                                self.push_toast(e, true);
                            }
                        }
                    }
                }
                UpdateBgEvent::StageDone(res) => {
                    self.update_state.downloading = false;
                    done = true;
                    match res {
                        Ok(st) => {
                            let v = st.version.clone();
                            self.update_state.progress = 1.0;
                            self.update_state.progress_label =
                                format!("Verified v{v} — ready to install & restart.");
                            self.update_state.staged = Some(st);
                            self.push_toast(
                                format!("DevPanel v{v} verified and ready to install."),
                                false,
                            );
                        }
                        Err(e) => {
                            self.update_state.last_error = Some(e.clone());
                            self.update_state.progress_label.clear();
                            self.push_toast(e, true);
                        }
                    }
                }
            }
        }
        if done {
            self.update_state.rx = None;
        }
    }

    pub fn current_project(&self) -> Option<&Project> {
        let id = self.selected_project_id.as_deref()?;
        self.snap.as_ref()?.projects.iter().find(|p| p.id == id)
    }

    pub fn counts(&self) -> AppCounts {
        let Some(ref snap) = self.snap else {
            return AppCounts::default();
        };
        let mut running = 0usize;
        let mut total_services = 0usize;
        let mut issues = 0usize;
        let mut unapproved = 0usize;
        let mut active_projects = 0usize;

        for p in &snap.projects {
            let mut proj_active = false;
            for s in &p.services {
                total_services += 1;
                if !s.approval.approved {
                    unapproved += 1;
                }
                if let Some(st) = snap.statuses.get(&s.id) {
                    if st.lifecycle.is_active() {
                        running += 1;
                        proj_active = true;
                    }
                    if matches!(
                        st.lifecycle,
                        ServiceLifecycle::Crashed
                            | ServiceLifecycle::Failed
                            | ServiceLifecycle::PortConflict
                            | ServiceLifecycle::BlockedByDependency
                    ) {
                        issues += 1;
                    }
                }
            }
            if proj_active {
                active_projects += 1;
            }
        }
        let port_conflicts = snap
            .ports
            .iter()
            .filter(|p| p.conflicts_with_service_id.is_some())
            .count();

        AppCounts {
            running,
            total_services,
            active_projects,
            total_projects: snap.projects.len(),
            issues,
            unapproved,
            port_conflicts,
        }
    }
}

#[derive(Default, Clone, Copy)]
pub struct AppCounts {
    pub running: usize,
    pub total_services: usize,
    pub active_projects: usize,
    pub total_projects: usize,
    pub issues: usize,
    pub unapproved: usize,
    pub port_conflicts: usize,
}

impl eframe::App for DevPanelApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_events(&ctx);
        while let Ok((msg, is_err)) = self.bg_toast_rx.try_recv() {
            self.push_toast(msg, is_err);
        }
        self.handle_tray_actions(&ctx);
        self.handle_shortcuts(&ctx);
        self.poll_logs_if_needed();
        self.poll_updates();

        // Initialize global hotkeys & clipboard opt-in load once snapshot arrives.
        if !self.hotkeys_initialized
            && let Some(ref snap) = self.snap
        {
            self.hotkey_bridge = GlobalHotkeyBridge::init(&snap.config.shortcuts, ctx.clone());
            self.hotkeys_initialized = true;
            let warnings = self
                .hotkey_bridge
                .as_ref()
                .map(|br| br.registered_warnings.clone())
                .unwrap_or_default();
            for w in warnings {
                self.push_toast(w, true);
            }
        }
        if !self.clipboard_loaded
            && let Some(ref snap) = self.snap
        {
            self.clipboard_store.settings = snap.config.clipboard.clone();
            self.clipboard_store
                .load_if_opted_in(&snap.paths.clipboard_file);
            self.clipboard_loaded = true;
        }
        if let Some(ref br) = self.hotkey_bridge {
            for act in br.poll() {
                self.window_visible = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                match act {
                    ShortcutAction::QuickLauncher => {
                        self.cmd_palette_open = false;
                        self.launcher.open = true;
                        self.launcher.query.clear();
                        self.launcher.selected_idx = 0;
                    }
                    ShortcutAction::ClipboardManager => {
                        self.active_view = NavView::Clipboard;
                    }
                    ShortcutAction::FileExplorer => self.active_view = NavView::Files,
                    ShortcutAction::ProcessManager => self.active_view = NavView::Processes,
                    ShortcutAction::PortManager => self.active_view = NavView::Ports,
                    ShortcutAction::Dashboard => self.active_view = NavView::Overview,
                }
            }
        }
        if self.clipboard_watcher.poll_into(&mut self.clipboard_store)
            && let Some(ref snap) = self.snap
        {
            let _ = self
                .clipboard_store
                .save_if_opted_in(&snap.paths.clipboard_file);
        }

        // Sync live macOS appearance when ThemeMode::System is active.
        let system_dark = ctx.input(|i| !matches!(i.raw.system_theme, Some(egui::Theme::Light)));
        let mode = self
            .snap
            .as_ref()
            .map(|s| s.config.general.theme)
            .unwrap_or(ThemeMode::System);
        let p = Palette::resolve(mode, system_dark);
        if self.applied_dark != Some(p.dark) {
            apply_theme(&ctx, &p, mode);
            self.applied_dark = Some(p.dark);
        }

        // Intercept red close button so services keep running cleanly in menu bar.
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_real_close {
            let close_to_tray = self
                .snap
                .as_ref()
                .map(|s| s.config.general.close_to_tray)
                .unwrap_or(true);
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if close_to_tray {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                self.window_visible = false;
            } else {
                self.request_quit();
            }
        }

        // Adaptive repaint interval for Apple Silicon energy efficiency:
        // drop to 1 Hz when hidden or idle; stay crisp at 4 Hz when streaming logs or running jobs.
        let any_active_service = self
            .snap
            .as_ref()
            .is_some_and(|s| s.statuses.values().any(|st| st.lifecycle.is_active()));
        let any_bg_job = self.busy_label.is_some()
            || self.monitor_state.storage_rx.is_some()
            || self.monitor_state.env_rx.is_some()
            || self.apps_state.rx.is_some()
            || self.apps_state.size_rx.is_some()
            || self.explorer.search_rx.is_some()
            || self.explorer.size_rx.is_some()
            || self.explorer.open_with_rx.is_some()
            || self.launcher.spotlight_rx.is_some()
            || self.utils_state.file_rx.is_some()
            || self.utils_state.tcp_rx.is_some()
            || self.utils_state.public_ip_rx.is_some()
            || self.utils_state.sys_rx.is_some()
            || self.update_state.rx.is_some();
        let streaming_logs = (self.drawer_open
            && self.drawer_tab == DrawerTab::ServiceLogs
            && self.drawer_auto_scroll)
            || (self.active_view == NavView::Services
                && self.services_tab == ServicesTab::LiveLogs
                && self.log_auto_scroll);
        let interval_ms = if !self.window_visible {
            1000
        } else if any_bg_job || streaming_logs || !self.toasts.is_empty() {
            250
        } else if any_active_service {
            750
        } else {
            1000
        };
        ctx.request_repaint_after(std::time::Duration::from_millis(interval_ms));

        let vp = ctx.content_rect().size();
        let compact_sidebar = self.sidebar_collapsed || vp.x < 960.0;
        let sidebar_w = if compact_sidebar { 58.0 } else { 228.0 };

        // --- Sidebar (Responsive: 228pt source list, auto-compacts to 58pt rail on narrow screens) ---
        let sidebar_resp = egui::Panel::left("devpanel_sidebar")
            .resizable(false)
            .exact_size(sidebar_w)
            .frame(
                egui::Frame::new()
                    .fill(p.bg_sidebar)
                    .inner_margin(if compact_sidebar {
                        Margin::symmetric(8, 12)
                    } else {
                        Margin::symmetric(12, 14)
                    }),
            )
            .show(ui, |ui| self.render_sidebar(ui, &p, compact_sidebar));
        let sr = sidebar_resp.response.rect;
        ctx.layer_painter(egui::LayerId::background()).line_segment(
            [
                egui::pos2(sr.right(), sr.top()),
                egui::pos2(sr.right(), sr.bottom()),
            ],
            Stroke::new(1.0, p.border),
        );

        // --- Bottom Output Drawer ---
        if self.drawer_open {
            let max_drawer = (vp.y * 0.55).max(160.0);
            let def_drawer = (vp.y * 0.30).clamp(140.0, 240.0);
            let drawer_resp = egui::Panel::bottom("devpanel_drawer")
                .resizable(true)
                .default_size(def_drawer)
                .min_size(140.0)
                .max_size(max_drawer)
                .frame(
                    egui::Frame::new()
                        .fill(p.bg_drawer)
                        .inner_margin(Margin::same(10)),
                )
                .show(ui, |ui| self.render_drawer(ui, &p));
            let dr = drawer_resp.response.rect;
            ctx.layer_painter(egui::LayerId::new(
                egui::Order::Middle,
                egui::Id::new("drawer_top_border"),
            ))
            .line_segment(
                [
                    egui::pos2(dr.left(), dr.top()),
                    egui::pos2(dr.right(), dr.top()),
                ],
                Stroke::new(1.0, p.drawer_border),
            );
        }

        // --- Top Toolbar ---
        let top_h = if vp.x < 780.0 { 50.0 } else { 52.0 };
        let top_resp = egui::Panel::top("devpanel_topbar")
            .exact_size(top_h)
            .frame(
                egui::Frame::new()
                    .fill(p.bg_canvas)
                    .inner_margin(Margin::symmetric(if vp.x < 960.0 { 14 } else { 20 }, 10)),
            )
            .show(ui, |ui| self.render_topbar(ui, &p));
        let tr = top_resp.response.rect;
        ctx.layer_painter(egui::LayerId::background()).line_segment(
            [
                egui::pos2(tr.left(), tr.bottom()),
                egui::pos2(tr.right(), tr.bottom()),
            ],
            Stroke::new(1.0, p.border),
        );

        // --- Central Workspace ---
        let margin_x = if vp.x < 960.0 { 14 } else { 24 };
        let margin_y = if vp.y < 680.0 { 14 } else { 20 };
        let cap_width = match self.active_view {
            NavView::Files | NavView::Processes | NavView::Ports | NavView::Storage => f32::MAX,
            NavView::Services if self.services_tab == ServicesTab::LiveLogs => f32::MAX,
            _ => 1360.0,
        };
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.bg_canvas)
                    .inner_margin(Margin::symmetric(margin_x, margin_y)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("central_scroll", self.active_view as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        crate::design_system::max_content_frame(ui, cap_width, |ui| {
                            match self.active_view {
                                NavView::Overview => views_overview::render_overview(self, ui, &p),
                                NavView::Files => views_files::render_file_explorer(self, ui, &p),
                                NavView::Projects => views_overview::render_projects(self, ui, &p),
                                NavView::Services => views_services::render_services(self, ui, &p),
                                NavView::Workspaces => {
                                    views_productivity::render_workspaces(self, ui, &p)
                                }
                                NavView::Processes => views_monitor::render_processes(self, ui, &p),
                                NavView::Ports => views_services::render_ports(self, ui, &p),
                                NavView::Apps => {
                                    views_productivity::render_apps_manager(self, ui, &p)
                                }
                                NavView::Clipboard => {
                                    views_productivity::render_clipboard_manager(self, ui, &p)
                                }
                                NavView::Environment => {
                                    views_monitor::render_environment(self, ui, &p)
                                }
                                NavView::Storage => views_monitor::render_storage(self, ui, &p),
                                NavView::FileUtils => {
                                    views_utilities::render_file_utils(self, ui, &p)
                                }
                                NavView::SystemUtils => {
                                    views_utilities::render_system_utils(self, ui, &p)
                                }
                                NavView::Activity => views_settings::render_activity(self, ui, &p),
                                NavView::Settings => views_settings::render_settings(self, ui, &p),
                            }
                        });
                    });
            });

        views_productivity::render_quick_launcher(self, &ctx, &p);
        modals::render_all_modals(self, &ctx, &p);
        onboarding::render_onboarding_wizard(self, &ctx, &p);
        self.render_toasts(&ctx, &p);
    }
}

impl DevPanelApp {
    fn render_sidebar(&mut self, ui: &mut egui::Ui, p: &Palette, compact: bool) {
        let counts = self.counts();
        if compact {
            self.render_sidebar_compact(ui, p, &counts);
            return;
        }

        // Brand mark + collapse button
        ui.horizontal(|ui| {
            let (ir, _) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(ir, CornerRadius::same(7), p.accent_fill);
            crate::design_system::paint_icon(
                ui.painter(),
                egui::Rect::from_center_size(ir.center(), egui::vec2(15.0, 15.0)),
                Icon::Layers,
                Color32::WHITE,
            );
            ui.label(
                RichText::new("DevPanel")
                    .size(TEXT_SECTION + 1.5)
                    .strong()
                    .color(p.text_primary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(
                    ui,
                    p,
                    Icon::ArrowLeft,
                    "Collapse sidebar (Cmd+\\)",
                    Some(p.text_muted),
                )
                .clicked()
                {
                    self.sidebar_collapsed = true;
                }
            });
        });

        ui.add_space(SPACE_MD);

        // Quick Command Palette trigger (Raycast style)
        let pal_resp =
            ui.allocate_response(egui::vec2(ui.available_width(), 30.0), egui::Sense::click());
        pal_resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                "Quick Search Command Palette",
            )
        });
        let pal_rect = pal_resp.rect;
        ui.painter().rect_filled(
            pal_rect,
            CornerRadius::same(7),
            if pal_resp.hovered() {
                p.bg_elevated
            } else {
                p.bg_input
            },
        );
        ui.painter().rect_stroke(
            pal_rect,
            CornerRadius::same(7),
            Stroke::new(
                if pal_resp.has_focus() { 2.0 } else { 1.0 },
                if pal_resp.has_focus() {
                    p.accent
                } else {
                    p.border
                },
            ),
            egui::StrokeKind::Inside,
        );
        crate::design_system::paint_icon(
            ui.painter(),
            egui::Rect::from_center_size(
                egui::pos2(pal_rect.left() + 14.0, pal_rect.center().y),
                egui::vec2(13.0, 13.0),
            ),
            Icon::Search,
            p.text_muted,
        );
        ui.painter().text(
            egui::pos2(pal_rect.left() + 28.0, pal_rect.center().y),
            egui::Align2::LEFT_CENTER,
            "Quick Search…",
            egui::FontId::proportional(TEXT_META),
            p.text_muted,
        );
        ui.painter().text(
            egui::pos2(pal_rect.right() - 10.0, pal_rect.center().y),
            egui::Align2::RIGHT_CENTER,
            "⌘K",
            egui::FontId::monospace(TEXT_CAPTION),
            p.text_muted,
        );
        if pal_resp
            .on_hover_text("Open Command Palette (Cmd+K)")
            .clicked()
        {
            self.launcher.open = false;
            self.cmd_palette_open = true;
            self.cmd_palette_query.clear();
            self.cmd_palette_idx = 0;
            self.cmd_palette_focus_pending = true;
        }

        ui.add_space(SPACE_MD);

        // Scrollable navigation body so the sidebar never clips on compact heights (e.g. 620pt).
        let footer_reserve = if counts.unapproved > 0 { 78.0 } else { 52.0 };
        let nav_height = (ui.available_height() - footer_reserve).max(120.0);
        egui::ScrollArea::vertical()
            .id_salt("sidebar_nav_scroll")
            .auto_shrink([false, false])
            .max_height(nav_height)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.5;
                ui.label(
                    RichText::new("NAVIGATION")
                        .size(TEXT_CAPTION)
                        .strong()
                        .color(p.text_muted),
                );
                ui.add_space(2.0);

                let running_badge = (counts.running > 0).then(|| counts.running.to_string());
                let project_badge =
                    (counts.total_projects > 0).then(|| counts.total_projects.to_string());
                let port_badge =
                    (counts.port_conflicts > 0).then(|| format!("{}!", counts.port_conflicts));
                let issue_badge = (counts.issues > 0).then(|| format!("{}!", counts.issues));

                if nav_item(
                    ui,
                    p,
                    Icon::Overview,
                    "Overview",
                    self.active_view == NavView::Overview,
                    None,
                    None,
                )
                .on_hover_text("Dashboard & quick actions (Cmd+1)")
                .clicked()
                {
                    self.active_view = NavView::Overview;
                }
                if nav_item(
                    ui,
                    p,
                    Icon::Projects,
                    "Projects",
                    self.active_view == NavView::Projects,
                    project_badge.as_deref(),
                    Some(p.text_muted),
                )
                .on_hover_text("Manage & discover local projects (Cmd+2)")
                .clicked()
                {
                    self.active_view = NavView::Projects;
                }
                if nav_item(
                    ui,
                    p,
                    Icon::Services,
                    "Services",
                    self.active_view == NavView::Services,
                    running_badge.as_deref(),
                    Some(p.ok),
                )
                .on_hover_text("All project services, system DBs, Docker & logs (Cmd+3)")
                .clicked()
                {
                    self.active_view = NavView::Services;
                    if self.services_tab == ServicesTab::LiveLogs {
                        self.fetch_merged_logs_now();
                    }
                }
                if nav_item(
                    ui,
                    p,
                    Icon::Ports,
                    "Ports",
                    self.active_view == NavView::Ports,
                    port_badge.as_deref(),
                    Some(p.err),
                )
                .on_hover_text("Inspect listening ports & resolve conflicts (Cmd+4)")
                .clicked()
                {
                    self.active_view = NavView::Ports;
                    let _ = self.engine.send(EngineCommand::RefreshPorts);
                }
                if nav_item(
                    ui,
                    p,
                    Icon::Activity,
                    "Activity",
                    self.active_view == NavView::Activity,
                    issue_badge.as_deref(),
                    Some(p.err),
                )
                .on_hover_text("Event history & Environment Health Doctor (Cmd+5)")
                .clicked()
                {
                    self.active_view = NavView::Activity;
                }
                ui.add_space(SPACE_SM);
                ui.label(
                    RichText::new("PRODUCTIVITY")
                        .size(TEXT_CAPTION)
                        .strong()
                        .color(p.text_muted),
                );
                if nav_item(
                    ui,
                    p,
                    Icon::Search,
                    "Quick Launcher",
                    self.launcher.open,
                    Some("⌥Space"),
                    Some(p.accent),
                )
                .on_hover_text("Global fuzzy launcher (Option+Space)")
                .clicked()
                {
                    self.cmd_palette_open = false;
                    self.launcher.open = true;
                    self.launcher.query.clear();
                    self.launcher.selected_idx = 0;
                }
                if nav_item(
                    ui,
                    p,
                    Icon::Folder,
                    "Files",
                    self.active_view == NavView::Files,
                    None,
                    None,
                )
                .on_hover_text("Windows Explorer-style file manager (Cmd+Shift+E)")
                .clicked()
                {
                    self.active_view = NavView::Files;
                }
                if nav_item(
                    ui,
                    p,
                    Icon::Layers,
                    "Workspaces",
                    self.active_view == NavView::Workspaces,
                    None,
                    None,
                )
                .on_hover_text("Launch coordinated apps, projects, and URLs")
                .clicked()
                {
                    self.active_view = NavView::Workspaces;
                }
                let clip_badge = (!self.clipboard_store.items.is_empty())
                    .then(|| self.clipboard_store.items.len().to_string());
                if nav_item(
                    ui,
                    p,
                    Icon::Copy,
                    "Clipboard",
                    self.active_view == NavView::Clipboard,
                    clip_badge.as_deref(),
                    Some(p.text_muted),
                )
                .on_hover_text("Clipboard history & snippets (Option+Shift+Space)")
                .clicked()
                {
                    self.active_view = NavView::Clipboard;
                }
                if nav_item(
                    ui,
                    p,
                    Icon::Apps,
                    "Apps",
                    self.active_view == NavView::Apps,
                    None,
                    None,
                )
                .on_hover_text("Installed apps & safe Trash uninstaller")
                .clicked()
                {
                    self.active_view = NavView::Apps;
                }

                ui.add_space(SPACE_SM);
                ui.label(
                    RichText::new("SYSTEM & TOOLS")
                        .size(TEXT_CAPTION)
                        .strong()
                        .color(p.text_muted),
                );
                if nav_item(
                    ui,
                    p,
                    Icon::Cpu,
                    "Processes",
                    self.active_view == NavView::Processes,
                    None,
                    None,
                )
                .on_hover_text("Activity Monitor-style process manager (Cmd+Shift+P)")
                .clicked()
                {
                    self.active_view = NavView::Processes;
                    self.monitor_state.refresh_processes();
                }
                if nav_item(
                    ui,
                    p,
                    Icon::Terminal,
                    "Environment",
                    self.active_view == NavView::Environment,
                    None,
                    None,
                )
                .on_hover_text("Java, Node, PHP, Rust toolchains & PATH")
                .clicked()
                {
                    self.active_view = NavView::Environment;
                }
                if nav_item(
                    ui,
                    p,
                    Icon::HardDrive,
                    "Storage",
                    self.active_view == NavView::Storage,
                    None,
                    None,
                )
                .on_hover_text("Disk analyzer, treemap, duplicates & dev caches")
                .clicked()
                {
                    self.active_view = NavView::Storage;
                }
                if nav_item(
                    ui,
                    p,
                    Icon::Sliders,
                    "File Utilities",
                    self.active_view == NavView::FileUtils,
                    None,
                    None,
                )
                .on_hover_text("Diff, hashes, batch rename, ZIP/TAR, folder sync")
                .clicked()
                {
                    self.active_view = NavView::FileUtils;
                }
                if nav_item(
                    ui,
                    p,
                    Icon::Shield,
                    "System Utilities",
                    self.active_view == NavView::SystemUtils,
                    None,
                    None,
                )
                .on_hover_text("Network, DNS, hosts, certificates, SSH, disks")
                .clicked()
                {
                    self.active_view = NavView::SystemUtils;
                }
                if nav_item(
                    ui,
                    p,
                    Icon::Settings,
                    "Settings",
                    self.active_view == NavView::Settings,
                    None,
                    None,
                )
                .on_hover_text(
                    "Preferences, shortcuts, permissions, runtimes & MCP (Cmd+6 / Cmd+,)",
                )
                .clicked()
                {
                    self.active_view = NavView::Settings;
                }

                // Start Profiles quick launch (always show header so first profile is discoverable)
                if let Some(snap) = self.snap.clone() {
                    ui.add_space(SPACE_SM);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("PROFILES")
                                .size(TEXT_CAPTION)
                                .strong()
                                .color(p.text_muted),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, p, Icon::Plus, "Create Start Profile", None)
                                .clicked()
                            {
                                self.profile_modal_open = true;
                            }
                        });
                    });
                    if snap.profiles.is_empty() {
                        if nav_item(
                            ui,
                            p,
                            Icon::Plus,
                            "New Profile…",
                            false,
                            None,
                            Some(p.text_muted),
                        )
                        .clicked()
                        {
                            self.profile_modal_open = true;
                        }
                    } else {
                        for prof in snap.profiles.iter().take(4) {
                            if nav_item(ui, p, Icon::Play, &prof.name, false, None, None)
                                .on_hover_text(
                                    prof.description
                                        .as_deref()
                                        .unwrap_or("Launch start profile"),
                                )
                                .clicked()
                            {
                                let _ = self.engine.send(EngineCommand::StartProfile {
                                    profile_id: prof.id.clone(),
                                });
                            }
                        }
                    }
                }
            }); // end sidebar_nav_scroll

        // Pinned footer: hairline separator + full-width Add Project button + review alert
        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            ui.add_space(2.0);
            let w = ui.available_width();
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 30.0), egui::Sense::click());
            let resp = resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Add a local project folder (Cmd+O)");
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Add Project")
            });
            let bg = if resp.is_pointer_button_down_on() {
                p.border_strong.linear_multiply(0.9)
            } else if resp.hovered() {
                if p.dark {
                    Color32::from_rgb(52, 60, 74)
                } else {
                    Color32::from_rgb(228, 232, 240)
                }
            } else {
                p.bg_elevated
            };
            ui.painter().rect_filled(rect, CornerRadius::same(7), bg);
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(7),
                Stroke::new(
                    if resp.has_focus() { 2.0 } else { 1.0 },
                    if resp.has_focus() { p.accent } else { p.border },
                ),
                egui::StrokeKind::Inside,
            );
            let galley = ui.painter().layout_no_wrap(
                "Add Project".to_string(),
                egui::FontId::proportional(TEXT_META),
                p.text_primary,
            );
            let total_w = 18.0 + galley.size().x;
            let start_x = rect.center().x - total_w * 0.5;
            crate::design_system::paint_icon(
                ui.painter(),
                egui::Rect::from_center_size(
                    egui::pos2(start_x + 6.5, rect.center().y),
                    egui::vec2(13.0, 13.0),
                ),
                Icon::Plus,
                p.text_primary,
            );
            ui.painter().galley(
                egui::pos2(start_x + 18.0, rect.center().y - galley.size().y * 0.5),
                galley,
                p.text_primary,
            );
            if resp.clicked() {
                self.open_folder_picker_add_project();
            }
            if counts.unapproved > 0 {
                ui.add_space(SPACE_XS);
                let resp = ui
                    .horizontal(|ui| {
                        draw_icon(ui, Icon::Shield, 12.5, p.warn);
                        ui.selectable_label(
                            false,
                            RichText::new(format!("{} command(s) to review", counts.unapproved))
                                .size(TEXT_META)
                                .color(p.warn),
                        )
                    })
                    .inner;
                if resp.clicked() {
                    self.active_view = NavView::Services;
                    self.services_tab = ServicesTab::ProjectServices;
                }
            }
            ui.add_space(SPACE_XS);
            ui.separator();
        });
    }

    fn render_sidebar_compact(&mut self, ui: &mut egui::Ui, p: &Palette, counts: &AppCounts) {
        use crate::design_system::nav_item_compact;
        ui.vertical_centered(|ui| {
            let (ir, resp) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::click());
            ui.painter()
                .rect_filled(ir, CornerRadius::same(7), p.accent_fill);
            crate::design_system::paint_icon(
                ui.painter(),
                egui::Rect::from_center_size(ir.center(), egui::vec2(16.0, 16.0)),
                Icon::Layers,
                Color32::WHITE,
            );
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Expand sidebar (Cmd+\\)")
                .clicked()
            {
                self.sidebar_collapsed = false;
            }
            ui.add_space(SPACE_SM);
            if nav_item_compact(
                ui,
                p,
                Icon::Search,
                "Command Palette (⌘K)",
                self.cmd_palette_open,
                None,
            )
            .clicked()
            {
                self.launcher.open = false;
                self.cmd_palette_open = true;
                self.cmd_palette_query.clear();
                self.cmd_palette_idx = 0;
                self.cmd_palette_focus_pending = true;
            }
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt("sidebar_compact_scroll")
                .max_height((ui.available_height() - 40.0).max(120.0))
                .show(ui, |ui| {
                    let navs = [
                        (Icon::Overview, "Overview (Cmd+1)", NavView::Overview, None),
                        (Icon::Projects, "Projects (Cmd+2)", NavView::Projects, None),
                        (
                            Icon::Services,
                            "Services (Cmd+3)",
                            NavView::Services,
                            (counts.running > 0).then_some(p.ok),
                        ),
                        (
                            Icon::Ports,
                            "Ports (Cmd+4)",
                            NavView::Ports,
                            (counts.port_conflicts > 0).then_some(p.err),
                        ),
                        (
                            Icon::Activity,
                            "Activity (Cmd+5)",
                            NavView::Activity,
                            (counts.issues > 0).then_some(p.err),
                        ),
                        (Icon::Folder, "File Explorer", NavView::Files, None),
                        (Icon::Layers, "Workspaces", NavView::Workspaces, None),
                        (Icon::Copy, "Clipboard", NavView::Clipboard, None),
                        (Icon::Apps, "Applications", NavView::Apps, None),
                        (Icon::Cpu, "Processes", NavView::Processes, None),
                        (Icon::Terminal, "Environment", NavView::Environment, None),
                        (Icon::HardDrive, "Storage", NavView::Storage, None),
                        (Icon::Sliders, "File Utilities", NavView::FileUtils, None),
                        (Icon::Shield, "System Utilities", NavView::SystemUtils, None),
                        (Icon::Settings, "Settings (Cmd+,)", NavView::Settings, None),
                    ];
                    for (ic, lbl, view, dot) in navs {
                        if nav_item_compact(ui, p, ic, lbl, self.active_view == view, dot).clicked()
                        {
                            self.active_view = view;
                            if view == NavView::Ports {
                                let _ = self.engine.send(EngineCommand::RefreshPorts);
                            } else if view == NavView::Processes {
                                self.monitor_state.refresh_processes();
                            } else if view == NavView::Services
                                && self.services_tab == ServicesTab::LiveLogs
                            {
                                self.fetch_merged_logs_now();
                            }
                        }
                    }
                });
            ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                if icon_button(ui, p, Icon::Plus, "Add Project (Cmd+O)", Some(p.accent)).clicked() {
                    self.open_folder_picker_add_project();
                }
            });
        });
    }

    fn render_topbar(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let counts = self.counts();
        let lan_active = self
            .snap
            .as_ref()
            .map(|s| s.statuses.values().filter(|st| st.lan_active).count())
            .unwrap_or(0);
        let narrow = ui.available_width() < 680.0;

        ui.horizontal_centered(|ui| {
            let title = match self.active_view {
                NavView::Overview => "Overview",
                NavView::Files => "File Explorer",
                NavView::Projects => "Projects",
                NavView::Services => "Services",
                NavView::Workspaces => "Workspaces",
                NavView::Processes => "Processes",
                NavView::Ports => "Ports",
                NavView::Apps => "Applications",
                NavView::Clipboard => "Clipboard Manager",
                NavView::Environment => "Dev Environment",
                NavView::Storage => "Storage Analyzer",
                NavView::FileUtils => "File Utilities",
                NavView::SystemUtils => "System Utilities",
                NavView::Activity => "Activity",
                NavView::Settings => "Settings",
            };
            ui.add(
                egui::Label::new(
                    RichText::new(title)
                        .size(TEXT_TITLE)
                        .strong()
                        .color(p.text_primary),
                )
                .truncate(),
            );

            if !narrow && let Some((ref label, _)) = self.busy_label {
                ui.add_space(SPACE_SM);
                ui.spinner();
                ui.add(
                    egui::Label::new(RichText::new(label).size(TEXT_META).color(p.text_muted))
                        .truncate(),
                );
            }
            if lan_active > 0 && !narrow {
                crate::design_system::status_badge(
                    ui,
                    Icon::QrCode,
                    &format!("LAN ({lan_active})"),
                    p.warn,
                );
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if icon_button(ui, p, Icon::Refresh, "Refresh status (Cmd+R)", None).clicked() {
                    self.set_busy("Refreshing…");
                    let _ = self.engine.send(EngineCommand::RefreshAll);
                }
                if icon_button(
                    ui,
                    p,
                    Icon::Logs,
                    "Toggle Output Drawer (Cmd+D)",
                    self.drawer_open.then_some(p.accent),
                )
                .clicked()
                {
                    self.drawer_open = !self.drawer_open;
                }
                if counts.running > 0 {
                    if narrow {
                        if icon_button(ui, p, Icon::Stop, "Stop All running services", Some(p.err))
                            .clicked()
                        {
                            let _ = self.engine.send(EngineCommand::StopAll);
                        }
                    } else if crate::design_system::danger_button(
                        ui,
                        p,
                        Some(Icon::Stop),
                        "Stop All",
                    )
                    .on_hover_text("Gracefully stop all running services")
                    .clicked()
                    {
                        let _ = self.engine.send(EngineCommand::StopAll);
                    }
                }
                if counts.total_services > counts.running {
                    if narrow {
                        if icon_button(
                            ui,
                            p,
                            Icon::Play,
                            "Start All approved services",
                            Some(p.accent),
                        )
                        .clicked()
                        {
                            let _ = self.engine.send(EngineCommand::StartAll);
                        }
                    } else if secondary_button(ui, p, Some(Icon::Play), "Start All")
                        .on_hover_text("Start all approved services in dependency order")
                        .clicked()
                    {
                        let _ = self.engine.send(EngineCommand::StartAll);
                    }
                }
                if icon_button(ui, p, Icon::Search, "Command Palette (Cmd+K)", None).clicked() {
                    self.launcher.open = false;
                    self.cmd_palette_open = true;
                    self.cmd_palette_query.clear();
                    self.cmd_palette_idx = 0;
                    self.cmd_palette_focus_pending = true;
                }
            });
        });
    }

    fn render_drawer(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let log_fg = p.drawer_fg;
        let narrow = ui.available_width() < 640.0;
        crate::design_system::dark_well_scope(ui, p, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(
                        self.drawer_tab == DrawerTab::ServiceLogs,
                        RichText::new("Service Logs").color(log_fg),
                    )
                    .clicked()
                {
                    self.drawer_tab = DrawerTab::ServiceLogs;
                }
                if ui
                    .selectable_label(
                        self.drawer_tab == DrawerTab::ActionOutput,
                        RichText::new(format!("Actions ({})", self.action_runs.len()))
                            .color(log_fg),
                    )
                    .clicked()
                {
                    self.drawer_tab = DrawerTab::ActionOutput;
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if icon_button(ui, p, Icon::Close, "Close drawer (Cmd+D)", Some(log_fg))
                        .clicked()
                    {
                        self.drawer_open = false;
                    }
                    if self.drawer_tab == DrawerTab::ServiceLogs {
                        let can_clear =
                            self.drawer_service_id.is_some() && !self.drawer_logs.is_empty();
                        ui.add_enabled_ui(can_clear, |ui| {
                            if crate::design_system::compact_button(ui, "Clear").clicked()
                                && let Some(ref sid) = self.drawer_service_id
                            {
                                let _ = self.engine.send(EngineCommand::ClearLogs {
                                    service_id: Some(sid.clone()),
                                });
                                self.drawer_logs.clear();
                            }
                        });
                        let copy_lbl = if self.is_recently_copied("drawer_logs") {
                            "Copied!"
                        } else {
                            "Copy"
                        };
                        ui.add_enabled_ui(!self.drawer_logs.is_empty(), |ui| {
                            if crate::design_system::compact_button(ui, copy_lbl).clicked() {
                                let text: String = self
                                    .drawer_logs
                                    .iter()
                                    .map(|l| l.plain.as_str())
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                self.copy_with_feedback(
                                    ui.ctx(),
                                    "drawer_logs",
                                    text,
                                    "Copied service logs.",
                                );
                            }
                        });
                        let pause_lbl = if self.drawer_auto_scroll {
                            "Pause"
                        } else {
                            "Resume"
                        };
                        if crate::design_system::compact_button(ui, pause_lbl).clicked() {
                            self.drawer_auto_scroll = !self.drawer_auto_scroll;
                        }
                        if !narrow {
                            let filter_w = (ui.available_width() * 0.45).clamp(90.0, 180.0);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.drawer_search)
                                    .hint_text("Filter logs…")
                                    .desired_width(filter_w),
                            );
                        }
                    } else if let Some(run_id) = self.selected_run_id.clone()
                        && let Some(exec) = self.action_runs.get(&run_id)
                        && exec.status == ActionStatus::Running
                        && crate::design_system::compact_button(ui, "Cancel Run").clicked()
                    {
                        let _ = self.engine.send(EngineCommand::CancelAction { run_id });
                    }
                });
            });
            ui.separator();

            match self.drawer_tab {
                DrawerTab::ServiceLogs => {
                    egui::ScrollArea::both()
                        .id_salt("drawer_service_logs_scroll")
                        .stick_to_bottom(self.drawer_auto_scroll)
                        .show(ui, |ui| {
                            if self.drawer_logs.is_empty() {
                                ui.add_space(SPACE_SM);
                                ui.horizontal(|ui| {
                                    draw_icon(ui, Icon::Logs, 14.0, p.drawer_muted);
                                    ui.label(
                                        RichText::new(
                                            "Logs appear here as soon as a service prints output.",
                                        )
                                        .color(p.drawer_muted),
                                    );
                                });
                            } else {
                                for entry in &self.drawer_logs {
                                    ui.label(spans_to_layout_job(&entry.spans, entry.stream, 12.0));
                                }
                            }
                        });
                }
                DrawerTab::ActionOutput => {
                    if let Some(exec) = self
                        .selected_run_id
                        .as_ref()
                        .and_then(|id| self.action_runs.get(id))
                    {
                        ui.horizontal(|ui| {
                            let (icon, lbl, col) = match exec.status {
                                ActionStatus::Running => {
                                    (Icon::Clock, "Running", Color32::from_rgb(251, 191, 36))
                                }
                                ActionStatus::Succeeded => (Icon::Check, "Succeeded", p.drawer_ok),
                                ActionStatus::Failed => (Icon::Alert, "Failed", p.drawer_err),
                                ActionStatus::Cancelled => {
                                    (Icon::Stop, "Cancelled", p.drawer_muted)
                                }
                            };
                            crate::design_system::status_badge(ui, icon, lbl, col);
                            let summary =
                                format!("{}  —  {}", exec.action_name, exec.command_display);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&summary)
                                        .color(p.drawer_fg)
                                        .monospace()
                                        .size(12.0),
                                )
                                .truncate(),
                            )
                            .on_hover_text(summary);
                        });
                        egui::ScrollArea::both()
                            .id_salt("drawer_action_output_scroll")
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                for entry in &exec.output_lines {
                                    ui.label(spans_to_layout_job(&entry.spans, entry.stream, 12.0));
                                }
                            });
                    } else {
                        ui.label(
                            RichText::new("Run any project action to watch its live output here.")
                                .color(p.drawer_muted),
                        );
                    }
                }
            }
        });
    }

    fn render_toasts(&mut self, ctx: &egui::Context, p: &Palette) {
        if self.toasts.is_empty() {
            return;
        }
        let max_w = (ctx.content_rect().width() - 36.0).clamp(200.0, 380.0);
        let bottom_offset = if self.drawer_open { -250.0 } else { -18.0 };
        let mut dismiss_idx = None;
        egui::Area::new(egui::Id::new("devpanel_toasts"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-18.0, bottom_offset))
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    for (idx, toast) in self.toasts.iter().enumerate() {
                        let col = if toast.is_error { p.err } else { p.ok };
                        let ic = if toast.is_error {
                            Icon::Alert
                        } else {
                            Icon::Check
                        };
                        egui::Frame::new()
                            .fill(p.bg_card)
                            .stroke(Stroke::new(1.0, col.linear_multiply(0.75)))
                            .corner_radius(CornerRadius::same(9))
                            .inner_margin(Margin::symmetric(12, 9))
                            .shadow(ctx.global_style().visuals.popup_shadow)
                            .show(ui, |ui| {
                                ui.set_max_width(max_w);
                                ui.horizontal_top(|ui| {
                                    draw_icon(ui, ic, 14.0, col);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&toast.message)
                                                .color(p.text_primary)
                                                .size(TEXT_META),
                                        )
                                        .wrap(),
                                    );
                                    if icon_button(
                                        ui,
                                        p,
                                        Icon::Close,
                                        "Dismiss",
                                        Some(p.text_muted),
                                    )
                                    .clicked()
                                    {
                                        dismiss_idx = Some(idx);
                                    }
                                });
                            });
                    }
                });
            });
        if let Some(i) = dismiss_idx
            && i < self.toasts.len()
        {
            self.toasts.remove(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use devpanel_core::config::AppPaths;
    use devpanel_core::runtime::spawn_engine;

    #[test]
    fn render_all_sidebar_views_and_modals_no_deadlock() {
        let dir = std::env::temp_dir().join(format!("devpanel_ui_test_{}", uuid::Uuid::new_v4()));
        let _ = std::fs::create_dir_all(&dir);
        let paths = AppPaths::from_override_root(dir.clone());
        let (engine, events) = spawn_engine(paths).expect("spawn test engine");
        let ctx = egui::Context::default();
        let (_tx, menu_rx) = std::sync::mpsc::channel();
        let (bg_toast_tx, bg_toast_rx) = std::sync::mpsc::channel();

        let mut app = DevPanelApp {
            engine,
            events,
            app_menu: None,
            menu_rx,
            tray: None,
            snap: None,
            active_view: NavView::Overview,
            projects_tab: ProjectsTab::Workspace,
            services_tab: ServicesTab::ProjectServices,
            activity_tab: ActivityTab::Events,
            settings_section: SettingsSection::General,
            selected_project_id: None,
            project_search: String::new(),
            project_group_filter: None,
            service_search: String::new(),
            new_profile_service_filter: String::new(),
            service_status_filter: ServiceFilterMode::All,
            sidebar_collapsed: false,
            drawer_open: true,
            drawer_tab: DrawerTab::ServiceLogs,
            drawer_service_id: None,
            drawer_search: String::new(),
            drawer_stream_filter: None,
            drawer_auto_scroll: true,
            drawer_logs: Vec::new(),
            merged_logs: Vec::new(),
            workbench_logs: Vec::new(),
            expo_qr_show_http: false,
            expo_info_cache: BTreeMap::new(),
            workbench_cache: BTreeMap::new(),
            bg_toast_tx,
            bg_toast_rx,
            log_search: String::new(),
            log_regex: false,
            log_stream_filter: None,
            log_selected_services: BTreeSet::new(),
            log_auto_scroll: true,
            action_runs: BTreeMap::new(),
            selected_run_id: None,
            last_log_poll: Instant::now(),
            env_views: BTreeMap::new(),
            revealed_env_keys: BTreeSet::new(),
            port_search: String::new(),
            port_only_conflicts: false,
            port_check_input: "3000".into(),
            port_check_result: None,
            history_zsh: true,
            history_bash: true,
            history_sessions: false,
            history_filter_verified_only: false,
            history_report: None,
            folder_scan_results: Vec::new(),
            selected_history_cmds: BTreeMap::new(),
            reveal_mcp_token: false,
            http_port_draft: "39742".into(),
            last_synced_mcp_port: None,
            notify_on_crash: true,
            notify_on_approval: true,
            notify_on_port_conflict: true,
            cached_login_item: None,
            cached_keychain_mcp: None,
            cached_permissions: None,
            update_state: UpdateUiState::default(),
            busy_label: None,
            copied_key: None,
            cmd_palette_open: false,
            cmd_palette_query: String::new(),
            cmd_palette_idx: 0,
            cmd_palette_focus_pending: false,
            onboarding_step: 0,
            onboarding_force_open: false,
            quit_modal_open: false,
            allow_real_close: false,
            window_visible: true,
            service_editor: None,
            action_editor: None,
            sys_service_editor: None,
            lan_modal: None,
            conflict_modal: None,
            confirm_delete: None,
            group_modal_open: false,
            new_group_name: String::new(),
            profile_modal_open: false,
            new_profile_name: String::new(),
            new_profile_desc: String::new(),
            new_profile_services: BTreeSet::new(),
            toasts: vec![ToastItem {
                message: "smoke".into(),
                is_error: false,
                created: Instant::now(),
            }],
            applied_dark: Some(true),
            explorer: FileExplorerState::default(),
            apps_state: AppsState::default(),
            workspaces_state: WorkspacesState::default(),
            launcher: LauncherState::default(),
            clipboard_ui: ClipboardUiState::default(),
            clipboard_store: ClipboardStore::new(ClipboardSettings::default()),
            clipboard_watcher: ClipboardWatcher::new(),
            monitor_state: MonitorState::default(),
            utils_state: UtilitiesState::default(),
            hotkey_bridge: None,
            hotkeys_initialized: true,
            clipboard_loaded: true,
        };

        // Wait briefly for initial snapshot from Tokio runtime
        for _ in 0..50 {
            app.drain_events(&ctx);
            if app.snap.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }

        let views = [
            NavView::Overview,
            NavView::Projects,
            NavView::Services,
            NavView::Ports,
            NavView::Activity,
            NavView::Files,
            NavView::Workspaces,
            NavView::Clipboard,
            NavView::Apps,
            NavView::Processes,
            NavView::Environment,
            NavView::Storage,
            NavView::FileUtils,
            NavView::SystemUtils,
            NavView::Settings,
        ];
        let settings_sections = [
            SettingsSection::General,
            SettingsSection::Appearance,
            SettingsSection::Shortcuts,
            SettingsSection::Permissions,
            SettingsSection::Environment,
            SettingsSection::Runtimes,
            SettingsSection::Notifications,
            SettingsSection::SecurityPrivacy,
            SettingsSection::McpIntegration,
            SettingsSection::Updates,
            SettingsSection::Advanced,
            SettingsSection::About,
        ];
        for (dark, (w, h)) in [(true, (1220.0, 760.0)), (false, (720.0, 560.0))] {
            let p = Palette::from_dark(dark);
            for view in views {
                app.active_view = view;
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(w, h),
                    )),
                    ..Default::default()
                };
                let _ = ctx.run_ui(input, |ui| {
                    let c = ui.ctx().clone();
                    let _ = egui::Panel::left("test_sb")
                        .exact_size(228.0)
                        .show(ui, |ui| {
                            app.render_sidebar(ui, &p, w < 960.0);
                        });
                    let _ = egui::Panel::bottom("test_dr").show(ui, |ui| {
                        app.render_drawer(ui, &p);
                    });
                    let _ = egui::Panel::top("test_tb").show(ui, |ui| {
                        app.render_topbar(ui, &p);
                    });
                    let _ = egui::CentralPanel::default().show(ui, |ui| match view {
                        NavView::Overview => views_overview::render_overview(&mut app, ui, &p),
                        NavView::Files => views_files::render_file_explorer(&mut app, ui, &p),
                        NavView::Projects => views_overview::render_projects(&mut app, ui, &p),
                        NavView::Services => views_services::render_services(&mut app, ui, &p),
                        NavView::Workspaces => {
                            views_productivity::render_workspaces(&mut app, ui, &p)
                        }
                        NavView::Processes => views_monitor::render_processes(&mut app, ui, &p),
                        NavView::Ports => views_services::render_ports(&mut app, ui, &p),
                        NavView::Apps => views_productivity::render_apps_manager(&mut app, ui, &p),
                        NavView::Clipboard => {
                            views_productivity::render_clipboard_manager(&mut app, ui, &p)
                        }
                        NavView::Environment => views_monitor::render_environment(&mut app, ui, &p),
                        NavView::Storage => views_monitor::render_storage(&mut app, ui, &p),
                        NavView::FileUtils => views_utilities::render_file_utils(&mut app, ui, &p),
                        NavView::SystemUtils => {
                            views_utilities::render_system_utils(&mut app, ui, &p)
                        }
                        NavView::Activity => views_settings::render_activity(&mut app, ui, &p),
                        NavView::Settings => views_settings::render_settings(&mut app, ui, &p),
                    });
                    app.launcher.open = true;
                    views_productivity::render_quick_launcher(&mut app, &c, &p);
                    app.launcher.open = false;
                    app.cmd_palette_open = true;
                    modals::render_all_modals(&mut app, &c, &p);
                    app.cmd_palette_open = false;
                    app.render_toasts(&c, &p);
                });
            }
            // Exercise secondary tabs and modals across every module.
            for tab in [ProjectsTab::Workspace, ProjectsTab::Discover] {
                app.projects_tab = tab;
                let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                    views_overview::render_projects(&mut app, ui, &p);
                });
            }
            for tab in [
                ServicesTab::ProjectServices,
                ServicesTab::SystemAndDocker,
                ServicesTab::LiveLogs,
            ] {
                app.services_tab = tab;
                let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                    views_services::render_services(&mut app, ui, &p);
                });
            }
            for tab in [ActivityTab::Events, ActivityTab::HealthDoctor] {
                app.activity_tab = tab;
                let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                    views_settings::render_activity(&mut app, ui, &p);
                });
            }
            for sec in settings_sections {
                app.settings_section = sec;
                let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                    views_settings::render_settings(&mut app, ui, &p);
                });
            }
            app.drawer_tab = DrawerTab::ActionOutput;
            app.onboarding_force_open = true;
            app.quit_modal_open = true;
            app.group_modal_open = true;
            app.profile_modal_open = true;
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                let c = ui.ctx().clone();
                let _ = egui::Panel::bottom("test_dr_act").show(ui, |ui| {
                    app.render_drawer(ui, &p);
                });
                onboarding::render_onboarding_wizard(&mut app, &c, &p);
                modals::render_all_modals(&mut app, &c, &p);
            });
            app.drawer_tab = DrawerTab::ServiceLogs;
            app.onboarding_force_open = false;
            app.quit_modal_open = false;
            app.group_modal_open = false;
            app.profile_modal_open = false;
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
