use crate::modals;
use crate::theme::{
    Palette, apply_theme, format_bytes, pill_badge, spans_to_layout_job, status_dot,
};
use crate::tray::{TrayAction, TrayController};
use crate::views;
use devpanel_core::history::{DiscoveredProject, HistoryScanReport};
use devpanel_core::lan::{LanActivationPlan, QrMatrix};
use devpanel_core::models::{
    ActionExecution, ActionStatus, CommandSource, CustomAction, EnvEntryView, LogEntry, LogStream,
    Project, ProjectGroup, RestartPolicy, ServiceConfig, ServiceLifecycle, StartProfile,
    SystemServiceDef, SystemServiceKind, ThemeMode,
};
use devpanel_core::process::LogQuery;
use devpanel_core::runtime::{EngineCommand, EngineEvent, EngineHandle, EngineSnapshot};
use devpanel_core::system::{PortAvailability, PortListener};
use egui::{Color32, RichText, Stroke};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Instant;
use tokio::sync::mpsc::Receiver;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavView {
    Projects,
    SystemServices,
    Ports,
    History,
    Logs,
    Runtimes,
    McpSecurity,
    Settings,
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
    tray: Option<TrayController>,
    pub snap: Option<EngineSnapshot>,

    pub active_view: NavView,
    pub selected_project_id: Option<String>,
    pub sidebar_search: String,

    // Logs & Drawer
    pub drawer_open: bool,
    pub drawer_tab: DrawerTab,
    pub drawer_service_id: Option<String>,
    pub drawer_search: String,
    pub drawer_stream_filter: Option<LogStream>,
    pub drawer_logs: Vec<LogEntry>,
    pub merged_logs: Vec<LogEntry>,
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

    // Modals & Overlays
    pub cmd_palette_open: bool,
    pub cmd_palette_query: String,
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

    // Notifications
    pub toasts: Vec<ToastItem>,
    pub applied_theme: Option<ThemeMode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawerTab {
    ServiceLogs,
    ActionOutput,
}

impl DevPanelApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        engine: EngineHandle,
        events: Receiver<EngineEvent>,
    ) -> Self {
        let tray = TrayController::init(cc.egui_ctx.clone());
        let p = Palette::for_mode(ThemeMode::Dark);
        apply_theme(&cc.egui_ctx, &p);

        Self {
            engine,
            events,
            tray,
            snap: None,
            active_view: NavView::Projects,
            selected_project_id: None,
            sidebar_search: String::new(),
            drawer_open: false,
            drawer_tab: DrawerTab::ServiceLogs,
            drawer_service_id: None,
            drawer_search: String::new(),
            drawer_stream_filter: None,
            drawer_logs: Vec::new(),
            merged_logs: Vec::new(),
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
            cmd_palette_open: false,
            cmd_palette_query: String::new(),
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
            applied_theme: Some(ThemeMode::Dark),
        }
    }

    pub fn push_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toasts.push(ToastItem {
            message: msg.into(),
            is_error,
            created: Instant::now(),
        });
        if self.toasts.len() > 5 {
            self.toasts.remove(0);
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.events.try_recv() {
            match ev {
                EngineEvent::Snapshot(snap) => {
                    let desired_theme = snap.config.general.theme;
                    if self.applied_theme != Some(desired_theme) {
                        apply_theme(ctx, &Palette::for_mode(desired_theme));
                        self.applied_theme = Some(desired_theme);
                    }
                    self.http_port_draft = snap.config.mcp.http_port.to_string();
                    if self.selected_project_id.is_none()
                        || !snap
                            .projects
                            .iter()
                            .any(|p| Some(&p.id) == self.selected_project_id.as_ref())
                    {
                        self.selected_project_id = snap.projects.first().map(|p| p.id.clone());
                    }
                    if let Some(ref mut tray) = self.tray {
                        tray.sync_menu(&snap.projects, &snap.statuses);
                    }
                    self.snap = Some(*snap);
                }
                EngineEvent::LogBatch { tag, entries } => {
                    if tag == "drawer" {
                        self.drawer_logs = entries;
                    } else if tag == "merged" {
                        self.merged_logs = entries;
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
                            "History scan complete: {} candidate(s), {} blocked, {} redacted.",
                            rep.projects.len(),
                            rep.blocked_commands_count,
                            rep.redacted_commands_count
                        ),
                        false,
                    );
                    self.history_report = Some(rep);
                }
                EngineEvent::FolderScanResult(items) => {
                    self.push_toast(format!("Found {} project folder(s).", items.len()), false);
                    self.folder_scan_results = items;
                }
                EngineEvent::LanPlanReady(plan) => {
                    let qr = QrMatrix::generate(&plan.lan_url).ok();
                    if let Some(ref mut lm) = self.lan_modal {
                        lm.active_plan = Some(plan);
                        lm.qr = qr;
                    }
                }
                EngineEvent::Toast { message, is_error } => {
                    self.push_toast(message, is_error);
                }
                EngineEvent::ShutdownComplete => {
                    self.allow_real_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        self.toasts.retain(|t| t.created.elapsed().as_secs() < 6);
    }

    fn handle_tray_actions(&mut self, ctx: &egui::Context) {
        let actions: Vec<TrayAction> = self
            .tray
            .as_ref()
            .map(TrayController::poll_actions)
            .unwrap_or_default();
        for action in actions {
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
                    self.quit_modal_open = true;
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        ctx.input(|i| {
            let cmd = i.modifiers.command || i.modifiers.ctrl;
            if cmd && i.key_pressed(egui::Key::K) {
                self.cmd_palette_open = !self.cmd_palette_open;
                self.cmd_palette_query.clear();
            }
            if cmd && i.key_pressed(egui::Key::R) {
                let _ = self.engine.send(EngineCommand::RefreshAll);
            }
            if cmd && i.key_pressed(egui::Key::Comma) {
                self.active_view = NavView::Settings;
            }
            if cmd && i.key_pressed(egui::Key::Q) {
                self.quit_modal_open = true;
            }
            if i.key_pressed(egui::Key::Escape) {
                self.cmd_palette_open = false;
            }
        });
    }

    fn poll_logs_if_needed(&mut self) {
        if self.last_log_poll.elapsed().as_millis() < 350 {
            return;
        }
        self.last_log_poll = Instant::now();
        if self.drawer_open
            && self.drawer_tab == DrawerTab::ServiceLogs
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
        if self.active_view == NavView::Logs {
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
                    search: if self.log_search.trim().is_empty() {
                        None
                    } else {
                        Some(self.log_search.clone())
                    },
                    use_regex: self.log_regex,
                    limit: 500,
                    offset: 0,
                },
            });
        }
    }

    pub fn open_folder_picker_add_project(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Select Project Folder")
            .pick_folder()
        {
            let _ = self.engine.send(EngineCommand::AddProjectFolder { path });
        }
    }

    pub fn open_folder_picker_scan(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Select Workspace Folder to Scan for Projects")
            .pick_folder()
        {
            let _ = self.engine.send(EngineCommand::ScanFolder { root: path });
        }
    }

    pub fn current_project(&self) -> Option<&Project> {
        let id = self.selected_project_id.as_deref()?;
        self.snap.as_ref()?.projects.iter().find(|p| p.id == id)
    }

    pub fn running_service_count(&self) -> (usize, usize) {
        let Some(ref snap) = self.snap else {
            return (0, 0);
        };
        let mut running = 0usize;
        let mut total = 0usize;
        for p in &snap.projects {
            for s in &p.services {
                total += 1;
                if snap
                    .statuses
                    .get(&s.id)
                    .is_some_and(|st| st.lifecycle.is_active())
                {
                    running += 1;
                }
            }
        }
        (running, total)
    }
}

impl eframe::App for DevPanelApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_events(&ctx);
        self.handle_tray_actions(&ctx);
        self.handle_shortcuts(&ctx);
        self.poll_logs_if_needed();

        // Intercept macOS red-close button so services keep running in the menu bar tray.
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_real_close {
            let close_to_tray = self
                .snap
                .as_ref()
                .map(|s| s.config.general.close_to_tray)
                .unwrap_or(true);
            if close_to_tray {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                self.window_visible = false;
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.quit_modal_open = true;
            }
        }

        // Smooth periodic repaint for live metrics, logs, and status updates.
        ctx.request_repaint_after(std::time::Duration::from_millis(250));

        let theme_mode = self
            .snap
            .as_ref()
            .map(|s| s.config.general.theme)
            .unwrap_or(ThemeMode::Dark);
        let p = Palette::for_mode(theme_mode);

        // --- Sidebar ---
        egui::Panel::left("devpanel_sidebar")
            .resizable(false)
            .exact_size(244.0)
            .frame(
                egui::Frame::new()
                    .fill(p.bg_sidebar)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(egui::Margin::same(12)),
            )
            .show_inside(ui, |ui| self.render_sidebar(ui, &p));

        // --- Bottom Output Drawer ---
        if self.drawer_open {
            egui::Panel::bottom("devpanel_drawer")
                .resizable(true)
                .default_size(210.0)
                .min_size(130.0)
                .frame(
                    egui::Frame::new()
                        .fill(p.bg_drawer)
                        .stroke(Stroke::new(1.0, p.border))
                        .inner_margin(egui::Margin::same(10)),
                )
                .show_inside(ui, |ui| self.render_drawer(ui, &p));
        }

        // --- Top Toolbar ---
        egui::Panel::top("devpanel_topbar")
            .exact_size(50.0)
            .frame(
                egui::Frame::new()
                    .fill(p.bg_canvas)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show_inside(ui, |ui| self.render_topbar(ui, &p));

        // --- Central Workspace ---
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.bg_canvas)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show_inside(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| match self.active_view {
                    NavView::Projects => views::render_projects_view(self, ui, &p),
                    NavView::SystemServices => views::render_system_services_view(self, ui, &p),
                    NavView::Ports => views::render_ports_view(self, ui, &p),
                    NavView::History => views::render_history_view(self, ui, &p),
                    NavView::Logs => views::render_merged_logs_view(self, ui, &p),
                    NavView::Runtimes => views::render_runtimes_view(self, ui, &p),
                    NavView::McpSecurity => views::render_mcp_security_view(self, ui, &p),
                    NavView::Settings => views::render_settings_view(self, ui, &p),
                });
            });

        // --- Overlays & Modals ---
        modals::render_all_modals(self, &ctx, &p);
        self.render_toasts(&ctx, &p);
    }
}

impl DevPanelApp {
    fn render_sidebar(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.horizontal(|ui| {
            status_dot(ui, p.ok, 10.0);
            ui.label(
                RichText::new("DevPanel")
                    .size(17.0)
                    .strong()
                    .color(p.text_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button("⌘K")
                    .on_hover_text("Command Palette (Cmd+K)")
                    .clicked()
                {
                    self.cmd_palette_open = true;
                    self.cmd_palette_query.clear();
                }
            });
        });
        ui.add_space(8.0);

        if ui
            .add_sized(
                [ui.available_width(), 30.0],
                egui::Button::new(
                    RichText::new("+ Add Project Folder")
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(p.accent),
            )
            .clicked()
        {
            self.open_folder_picker_add_project();
        }
        ui.add_space(8.0);

        ui.add(
            egui::TextEdit::singleline(&mut self.sidebar_search)
                .hint_text("Search projects & views…")
                .desired_width(f32::INFINITY),
        );
        ui.add_space(10.0);

        ui.label(
            RichText::new("WORKSPACE")
                .size(10.5)
                .strong()
                .color(p.text_muted),
        );
        let nav_items = [
            (NavView::Projects, "Projects"),
            (NavView::SystemServices, "System Services"),
            (NavView::Ports, "Ports & Conflicts"),
            (NavView::History, "History Discovery"),
            (NavView::Logs, "Merged Logs"),
            (NavView::Runtimes, "Runtimes & Env"),
            (NavView::McpSecurity, "MCP & Security"),
            (NavView::Settings, "Settings"),
        ];
        for (view, label) in nav_items {
            let selected = self.active_view == view;
            let resp = ui.selectable_label(
                selected,
                RichText::new(label).color(if selected {
                    p.text_primary
                } else {
                    p.text_secondary
                }),
            );
            if resp.clicked() {
                self.active_view = view;
                if view == NavView::Ports {
                    let _ = self.engine.send(EngineCommand::RefreshPorts);
                } else if view == NavView::SystemServices {
                    let _ = self.engine.send(EngineCommand::RefreshSystemServices);
                    let _ = self.engine.send(EngineCommand::RefreshDocker);
                }
            }
        }

        ui.add_space(12.0);
        ui.separator();
        ui.add_space(6.0);

        if let Some(snap) = self.snap.clone() {
            // Start Profiles quick launch
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("PROFILES")
                        .size(10.5)
                        .strong()
                        .color(p.text_muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button("+")
                        .on_hover_text("Create Start Profile")
                        .clicked()
                    {
                        self.profile_modal_open = true;
                    }
                });
            });
            for prof in &snap.profiles {
                if ui
                    .small_button(format!("▶ {}", prof.name))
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

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("PROJECTS")
                        .size(10.5)
                        .strong()
                        .color(p.text_muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button("+Grp")
                        .on_hover_text("New Project Group")
                        .clicked()
                    {
                        self.group_modal_open = true;
                    }
                });
            });

            let needle = self.sidebar_search.to_lowercase();
            egui::ScrollArea::vertical().show(ui, |ui| {
                let mut shown_any = false;
                for group in &snap.groups {
                    let members: Vec<&Project> = snap
                        .projects
                        .iter()
                        .filter(|pr| pr.group_id.as_deref() == Some(group.id.as_str()))
                        .filter(|pr| needle.is_empty() || pr.name.to_lowercase().contains(&needle))
                        .collect();
                    if members.is_empty() {
                        continue;
                    }
                    shown_any = true;
                    egui::CollapsingHeader::new(
                        RichText::new(&group.name).strong().color(p.text_secondary),
                    )
                    .default_open(!group.collapsed)
                    .show(ui, |ui| {
                        for pr in members {
                            self.render_sidebar_project_row(ui, pr, &snap, p);
                        }
                    });
                }
                let ungrouped: Vec<&Project> = snap
                    .projects
                    .iter()
                    .filter(|pr| pr.group_id.is_none())
                    .filter(|pr| needle.is_empty() || pr.name.to_lowercase().contains(&needle))
                    .collect();
                for pr in ungrouped {
                    shown_any = true;
                    self.render_sidebar_project_row(ui, pr, &snap, p);
                }
                if !shown_any {
                    ui.label(
                        RichText::new("No projects yet.")
                            .size(12.0)
                            .color(p.text_muted),
                    );
                }
            });
        }
    }

    fn render_sidebar_project_row(
        &mut self,
        ui: &mut egui::Ui,
        pr: &Project,
        snap: &EngineSnapshot,
        p: &Palette,
    ) {
        let running = pr
            .services
            .iter()
            .filter(|s| {
                snap.statuses
                    .get(&s.id)
                    .is_some_and(|st| st.lifecycle == ServiceLifecycle::Running)
            })
            .count();
        let has_err = pr.services.iter().any(|s| {
            snap.statuses.get(&s.id).is_some_and(|st| {
                matches!(
                    st.lifecycle,
                    ServiceLifecycle::Crashed
                        | ServiceLifecycle::Failed
                        | ServiceLifecycle::PortConflict
                        | ServiceLifecycle::BlockedByDependency
                )
            })
        });
        let dot_color = if has_err {
            p.err
        } else if running > 0 {
            p.ok
        } else {
            p.text_muted
        };
        let is_selected = self.active_view == NavView::Projects
            && self.selected_project_id.as_deref() == Some(pr.id.as_str());
        ui.horizontal(|ui| {
            status_dot(ui, dot_color, 8.0);
            if ui
                .selectable_label(
                    is_selected,
                    format!("{} ({running}/{})", pr.name, pr.services.len()),
                )
                .clicked()
            {
                self.selected_project_id = Some(pr.id.clone());
                self.active_view = NavView::Projects;
                let _ = self.engine.send(EngineCommand::LoadEnvViews {
                    project_id: pr.id.clone(),
                });
            }
        });
    }

    fn render_topbar(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let (running, total) = self.running_service_count();
        let lan_active_count = self
            .snap
            .as_ref()
            .map(|s| s.statuses.values().filter(|st| st.lan_active).count())
            .unwrap_or(0);

        ui.horizontal_centered(|ui| {
            let title = match self.active_view {
                NavView::Projects => self
                    .current_project()
                    .map(|pr| pr.name.clone())
                    .unwrap_or_else(|| "Projects".into()),
                NavView::SystemServices => "System Services & Docker".into(),
                NavView::Ports => "Native Port Discovery".into(),
                NavView::History => "History & Workspace Discovery".into(),
                NavView::Logs => "Merged Logs".into(),
                NavView::Runtimes => "Runtimes & Shell Environment".into(),
                NavView::McpSecurity => "MCP & Security".into(),
                NavView::Settings => "Settings".into(),
            };
            ui.label(
                RichText::new(title)
                    .size(16.0)
                    .strong()
                    .color(p.text_primary),
            );
            pill_badge(
                ui,
                &format!("{running}/{total} Running"),
                if running > 0 { p.ok } else { p.text_muted },
            );
            if lan_active_count > 0 {
                pill_badge(ui, &format!("LAN Active ({lan_active_count})"), p.warn);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Output").clicked() {
                    self.drawer_open = !self.drawer_open;
                }
                if ui.button("Refresh").clicked() {
                    let _ = self.engine.send(EngineCommand::RefreshAll);
                }
                if ui.button("Stop All").clicked() {
                    let _ = self.engine.send(EngineCommand::StopAll);
                }
                if ui.button("Start All").clicked() {
                    let _ = self.engine.send(EngineCommand::StartAll);
                }
                if let Some(ref snap) = self.snap {
                    let icon = if matches!(snap.config.general.theme, ThemeMode::Light) {
                        "Dark"
                    } else {
                        "Light"
                    };
                    if ui.button(icon).clicked() {
                        let mut cfg = snap.config.clone();
                        cfg.general.theme = if matches!(cfg.general.theme, ThemeMode::Light) {
                            ThemeMode::Dark
                        } else {
                            ThemeMode::Light
                        };
                        let _ = self
                            .engine
                            .send(EngineCommand::UpdateAppConfig { config: cfg });
                    }
                }
            });
        });
    }

    fn render_drawer(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.horizontal(|ui| {
            if ui
                .selectable_label(
                    self.drawer_tab == DrawerTab::ServiceLogs,
                    RichText::new("Service Logs").color(Color32::from_rgb(220, 226, 236)),
                )
                .clicked()
            {
                self.drawer_tab = DrawerTab::ServiceLogs;
            }
            if ui
                .selectable_label(
                    self.drawer_tab == DrawerTab::ActionOutput,
                    RichText::new(format!("Action Output ({})", self.action_runs.len()))
                        .color(Color32::from_rgb(220, 226, 236)),
                )
                .clicked()
            {
                self.drawer_tab = DrawerTab::ActionOutput;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Close").clicked() {
                    self.drawer_open = false;
                }
                if self.drawer_tab == DrawerTab::ServiceLogs {
                    if ui.small_button("Clear").clicked()
                        && let Some(ref sid) = self.drawer_service_id
                    {
                        let _ = self.engine.send(EngineCommand::ClearLogs {
                            service_id: Some(sid.clone()),
                        });
                        self.drawer_logs.clear();
                    }
                    if ui.small_button("Copy").clicked() {
                        let text: String = self
                            .drawer_logs
                            .iter()
                            .map(|l| l.plain.as_str())
                            .collect::<Vec<_>>()
                            .join("\n");
                        ui.ctx().copy_text(text);
                        self.push_toast("Copied service logs to clipboard.", false);
                    }
                    ui.checkbox(&mut self.log_auto_scroll, "Auto-scroll");
                    for (lbl, val) in [
                        ("All", None),
                        ("Out", Some(LogStream::Stdout)),
                        ("Err", Some(LogStream::Stderr)),
                    ] {
                        if ui
                            .selectable_label(self.drawer_stream_filter == val, lbl)
                            .clicked()
                        {
                            self.drawer_stream_filter = val;
                        }
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.drawer_search)
                            .hint_text("Filter logs…")
                            .desired_width(150.0),
                    );
                } else if let Some(run_id) = self.selected_run_id.clone()
                    && let Some(exec) = self.action_runs.get(&run_id)
                    && exec.status == ActionStatus::Running
                    && ui.small_button("Cancel Run").clicked()
                {
                    let _ = self.engine.send(EngineCommand::CancelAction { run_id });
                }
            });
        });
        ui.separator();

        match self.drawer_tab {
            DrawerTab::ServiceLogs => {
                egui::ScrollArea::vertical()
                    .stick_to_bottom(self.log_auto_scroll)
                    .show(ui, |ui| {
                        if self.drawer_logs.is_empty() {
                            ui.label(
                                RichText::new(
                                    "No log lines yet. Select a service and click 'Logs'.",
                                )
                                .color(p.text_muted),
                            );
                        } else {
                            for entry in &self.drawer_logs {
                                let job = spans_to_layout_job(&entry.spans, entry.stream, 11.5);
                                ui.label(job);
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
                        let color = match exec.status {
                            ActionStatus::Running => p.warn,
                            ActionStatus::Succeeded => p.ok,
                            ActionStatus::Failed | ActionStatus::Cancelled => p.err,
                        };
                        pill_badge(ui, &format!("{:?}", exec.status), color);
                        ui.label(
                            RichText::new(format!(
                                "{} — `{}`",
                                exec.action_name, exec.command_display
                            ))
                            .color(Color32::from_rgb(200, 210, 224))
                            .monospace()
                            .size(11.5),
                        );
                        if let Some(code) = exec.exit_code {
                            ui.label(RichText::new(format!("exit {code}")).color(color));
                        }
                    });
                    egui::ScrollArea::vertical()
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for entry in &exec.output_lines {
                                ui.label(spans_to_layout_job(&entry.spans, entry.stream, 11.5));
                            }
                        });
                } else {
                    ui.label(
                        RichText::new("Run a custom action to inspect its live output here.")
                            .color(p.text_muted),
                    );
                }
            }
        }
    }

    fn render_toasts(&self, ctx: &egui::Context, p: &Palette) {
        if self.toasts.is_empty() {
            return;
        }
        egui::Area::new(egui::Id::new("devpanel_toasts"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -16.0))
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    for toast in &self.toasts {
                        let col = if toast.is_error { p.err } else { p.ok };
                        egui::Frame::new()
                            .fill(p.bg_card)
                            .stroke(Stroke::new(1.0, col))
                            .corner_radius(egui::CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_max_width(420.0);
                                ui.label(
                                    RichText::new(&toast.message)
                                        .color(p.text_primary)
                                        .size(12.5),
                                );
                            });
                    }
                });
            });
    }
}

pub fn render_metric_text(cpu: f32, rss_bytes: u64, children: usize) -> String {
    format!(
        "CPU {cpu:.1}% • RAM {} • {children} child",
        format_bytes(rss_bytes)
    )
}

#[allow(dead_code)]
pub fn _type_anchors(
    _g: ProjectGroup,
    _pr: StartProfile,
    _d: SystemServiceDef,
    _a: CustomAction,
    _s: ServiceConfig,
    _p: PathBuf,
) {
}
