//! Quick Launcher (Raycast-style Option+Space), Clipboard Manager (Option+Shift+Space),
//! Application Manager (with safe Trash uninstaller), and Workspace Manager.

use crate::app::{DevPanelApp, NavView};
use crate::design_system::{
    Icon, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_META, TEXT_MONO,
    TEXT_SECTION, card, danger_button, draw_icon, empty_state, form_row, icon_button, kbd_chip,
    primary_button, search_field, secondary_button, section_header, status_badge, subtle_panel,
};
use crate::theme::{Palette, format_bytes};
use devpanel_core::apps::{
    AppLeftover, InstalledApp, calculate_app_size, discover_installed_apps, find_app_leftovers,
    uninstall_to_trash,
};
use devpanel_core::fuzzy::score_with_usage;
use devpanel_core::macos_native::{
    launch_app, open_with_default, reveal_in_finder, spotlight_search,
};
use devpanel_core::runtime::EngineCommand;
use devpanel_core::workspaces::{
    WorkspaceLaunchReport, WorkspaceProfile, WorkspacesConfig, launch_workspace,
};
use egui::{Align, Align2, Color32, CornerRadius, Layout, Margin, RichText, Stroke, Ui};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use uuid::Uuid;

// === State Structs ===

#[derive(Default)]
pub struct AppsState {
    pub apps: Vec<InstalledApp>,
    pub search: String,
    pub show_system: bool,
    pub loaded: bool,
    pub rx: Option<Receiver<Vec<InstalledApp>>>,
    pub size_rx: Option<Receiver<(PathBuf, u64)>>,
    pub uninstall_modal: Option<(InstalledApp, Vec<AppLeftover>, bool)>,
}

impl AppsState {
    pub fn ensure_loaded(&mut self) {
        if self.loaded || self.rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(discover_installed_apps());
        });
        self.rx = Some(rx);
    }

    pub fn refresh(&mut self) {
        self.loaded = false;
        self.rx = None;
        self.ensure_loaded();
    }

    pub fn poll(&mut self) {
        if let Some(ref rx) = self.rx
            && let Ok(list) = rx.try_recv()
        {
            self.apps = list;
            self.loaded = true;
            self.rx = None;
        }
        if let Some(ref rx) = self.size_rx
            && let Ok((path, bytes)) = rx.try_recv()
        {
            if let Some(a) = self.apps.iter_mut().find(|x| x.path == path) {
                a.size_bytes = Some(bytes);
            }
            self.size_rx = None;
        }
    }

    fn compute_size(&mut self, path: PathBuf) {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let sz = calculate_app_size(&path);
            let _ = tx.send((path, sz));
        });
        self.size_rx = Some(rx);
    }
}

pub struct WorkspacesState {
    pub config: WorkspacesConfig,
    pub loaded: bool,
    pub last_report: Option<WorkspaceLaunchReport>,
    pub new_name: String,
    pub new_desc: String,
    pub new_apps: String,
    pub new_urls: String,
    pub new_ide: String,
}

impl Default for WorkspacesState {
    fn default() -> Self {
        Self {
            config: WorkspacesConfig::default(),
            loaded: false,
            last_report: None,
            new_name: String::new(),
            new_desc: String::new(),
            new_apps: "Visual Studio Code, Terminal".into(),
            new_urls: "http://localhost:3000".into(),
            new_ide: "Visual Studio Code".into(),
        }
    }
}

#[derive(Default)]
pub struct LauncherState {
    pub open: bool,
    pub query: String,
    pub selected_idx: usize,
    pub usage_counts: BTreeMap<String, u32>,
    pub recent_queries: Vec<String>,
    pub spotlight_query: String,
    pub spotlight_results: Vec<PathBuf>,
    pub spotlight_rx: Option<Receiver<(String, Vec<PathBuf>)>>,
    pub spotlight_last_query_at: Option<std::time::Instant>,
}

impl LauncherState {
    pub fn poll_spotlight(&mut self, query: &str) {
        if let Some(ref rx) = self.spotlight_rx
            && let Ok((done_q, results)) = rx.try_recv()
        {
            if done_q == query.trim() {
                self.spotlight_results = results;
            }
            self.spotlight_rx = None;
        }
        let trimmed = query.trim();
        if trimmed.len() < 3 {
            self.spotlight_results.clear();
            self.spotlight_query.clear();
            self.spotlight_last_query_at = None;
            return;
        }
        if trimmed != self.spotlight_query {
            let now = std::time::Instant::now();
            match self.spotlight_last_query_at {
                Some(ts) if ts.elapsed().as_millis() >= 200 => {
                    self.spotlight_query = trimmed.to_string();
                    self.spotlight_last_query_at = Some(now);
                    let q_owned = trimmed.to_string();
                    let scope = directories::BaseDirs::new()
                        .map(|b| b.home_dir().to_owned())
                        .unwrap_or_else(|| PathBuf::from("/Users"));
                    let (tx, rx) = mpsc::channel();
                    std::thread::spawn(move || {
                        let hits = spotlight_search(&q_owned, &scope, 12);
                        let _ = tx.send((q_owned, hits));
                    });
                    self.spotlight_rx = Some(rx);
                }
                None => {
                    self.spotlight_last_query_at = Some(now);
                }
                _ => {}
            }
        }
    }
}

#[derive(Default)]
pub struct ClipboardUiState {
    pub search: String,
    pub category: String,
    pub snippet_cat: String,
    pub snippet_text: String,
    pub new_excluded_bundle: String,
}

// =========================================================================
// GLOBAL QUICK LAUNCHER (Option+Space)
// =========================================================================

pub fn render_quick_launcher(app: &mut DevPanelApp, ctx: &egui::Context, p: &Palette) {
    if !app.launcher.open {
        return;
    }
    app.apps_state.ensure_loaded();
    app.apps_state.poll();
    let q_now = app.launcher.query.clone();
    app.launcher.poll_spotlight(&q_now);

    #[derive(Clone)]
    enum LaunchKind {
        Nav(NavView),
        App(String),
        Project(String),
        Dir(PathBuf),
        SpotlightFile(PathBuf),
        Clipboard(String),
        ProcessFocus(u32),
        StartAll,
        StopAll,
        AddProject,
    }

    struct Hit {
        key: String,
        score: i64,
        icon: Icon,
        category: &'static str,
        title: String,
        subtitle: String,
        kind: LaunchKind,
    }

    let q = app.launcher.query.trim().to_string();
    let mut hits: Vec<Hit> = Vec::new();
    let push_if = |hits: &mut Vec<Hit>,
                   usage: &BTreeMap<String, u32>,
                   key: String,
                   icon: Icon,
                   cat: &'static str,
                   title: String,
                   subtitle: String,
                   kind: LaunchKind| {
        let u = usage.get(&key).copied().unwrap_or(0);
        if let Some(sc) = score_with_usage(&q, &format!("{title} {subtitle}"), u) {
            hits.push(Hit {
                key,
                score: sc,
                icon,
                category: cat,
                title,
                subtitle,
                kind,
            });
        }
    };

    // Core DevPanel commands
    for (k, t, kind) in [
        (
            "nav:dash",
            "Dashboard Overview",
            LaunchKind::Nav(NavView::Overview),
        ),
        (
            "nav:files",
            "File Explorer",
            LaunchKind::Nav(NavView::Files),
        ),
        ("nav:proj", "Projects", LaunchKind::Nav(NavView::Projects)),
        (
            "nav:svc",
            "Services & Logs",
            LaunchKind::Nav(NavView::Services),
        ),
        (
            "nav:proc",
            "Process Manager",
            LaunchKind::Nav(NavView::Processes),
        ),
        ("nav:ports", "Port Manager", LaunchKind::Nav(NavView::Ports)),
        (
            "nav:apps",
            "Application Manager",
            LaunchKind::Nav(NavView::Apps),
        ),
        (
            "nav:clip",
            "Clipboard Manager",
            LaunchKind::Nav(NavView::Clipboard),
        ),
        (
            "nav:env",
            "Development Environment",
            LaunchKind::Nav(NavView::Environment),
        ),
        (
            "nav:ws",
            "Workspace Manager",
            LaunchKind::Nav(NavView::Workspaces),
        ),
        (
            "nav:stor",
            "Storage Analyzer",
            LaunchKind::Nav(NavView::Storage),
        ),
        (
            "nav:futil",
            "File Utilities",
            LaunchKind::Nav(NavView::FileUtils),
        ),
        (
            "nav:sutil",
            "System & Network Utilities",
            LaunchKind::Nav(NavView::SystemUtils),
        ),
        ("cmd:start", "Start All Services", LaunchKind::StartAll),
        ("cmd:stop", "Stop All Services", LaunchKind::StopAll),
        ("cmd:addp", "Add Project Folder…", LaunchKind::AddProject),
    ] {
        push_if(
            &mut hits,
            &app.launcher.usage_counts,
            k.into(),
            Icon::Command,
            "Command",
            t.into(),
            "DevPanel".into(),
            kind,
        );
    }

    if let Some(ref snap) = app.snap {
        for pr in &snap.projects {
            push_if(
                &mut hits,
                &app.launcher.usage_counts,
                format!("proj:{}", pr.id),
                Icon::Projects,
                "Project",
                pr.name.clone(),
                pr.root_path.display().to_string(),
                LaunchKind::Project(pr.id.clone()),
            );
        }
        for fav in &snap.config.favorite_dirs {
            let n = fav
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            push_if(
                &mut hits,
                &app.launcher.usage_counts,
                format!("fav:{}", fav.display()),
                Icon::Star,
                "Favorite",
                n,
                fav.display().to_string(),
                LaunchKind::Dir(fav.clone()),
            );
        }
        for rec in &snap.config.recent_dirs {
            let n = rec
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            push_if(
                &mut hits,
                &app.launcher.usage_counts,
                format!("rec:{}", rec.display()),
                Icon::Clock,
                "Recent Dir",
                n,
                rec.display().to_string(),
                LaunchKind::Dir(rec.clone()),
            );
        }
    }

    for a in app.apps_state.apps.iter().take(120) {
        push_if(
            &mut hits,
            &app.launcher.usage_counts,
            format!("app:{}", a.name),
            Icon::Apps,
            "App",
            a.name.clone(),
            a.path.display().to_string(),
            LaunchKind::App(a.path.to_string_lossy().into_owned()),
        );
    }

    for c in app.clipboard_store.items.iter().take(20) {
        let preview: String = c
            .content
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(60)
            .collect();
        push_if(
            &mut hits,
            &app.launcher.usage_counts,
            format!("clip:{}", c.id),
            Icon::Copy,
            "Clipboard",
            preview,
            c.category.clone(),
            LaunchKind::Clipboard(c.content.clone()),
        );
    }

    if !q.is_empty() {
        for proc_item in app.monitor_state.processes.iter().take(80) {
            push_if(
                &mut hits,
                &app.launcher.usage_counts,
                format!("pid:{}", proc_item.pid),
                Icon::Cpu,
                "Process",
                proc_item.name.clone(),
                format!("PID {}", proc_item.pid),
                LaunchKind::ProcessFocus(proc_item.pid),
            );
        }
        for sp in app.launcher.spotlight_results.iter().take(12) {
            let title = sp
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| sp.display().to_string());
            let is_dir = sp.is_dir();
            hits.push(Hit {
                key: format!("md:{}", sp.display()),
                score: 10
                    + app
                        .launcher
                        .usage_counts
                        .get(&format!("md:{}", sp.display()))
                        .copied()
                        .unwrap_or(0) as i64,
                icon: if is_dir { Icon::Folder } else { Icon::File },
                category: "Spotlight",
                title,
                subtitle: sp.display().to_string(),
                kind: if is_dir {
                    LaunchKind::Dir(sp.clone())
                } else {
                    LaunchKind::SpotlightFile(sp.clone())
                },
            });
        }
    }

    hits.sort_by_key(|a| std::cmp::Reverse(a.score));
    hits.truncate(30);
    if !hits.is_empty() {
        app.launcher.selected_idx = app.launcher.selected_idx.min(hits.len() - 1);
    } else {
        app.launcher.selected_idx = 0;
    }

    let mut chosen: Option<Hit> = None;
    let mut keep_open = true;
    ctx.input(|i| {
        if i.key_pressed(egui::Key::ArrowDown) && !hits.is_empty() {
            app.launcher.selected_idx = (app.launcher.selected_idx + 1) % hits.len();
        }
        if i.key_pressed(egui::Key::ArrowUp) && !hits.is_empty() {
            app.launcher.selected_idx = (app.launcher.selected_idx + hits.len() - 1) % hits.len();
        }
        if i.key_pressed(egui::Key::Escape) {
            keep_open = false;
        }
        if i.key_pressed(egui::Key::Enter)
            && let Some(h) = hits.get(app.launcher.selected_idx)
        {
            chosen = Some(Hit {
                key: h.key.clone(),
                score: h.score,
                icon: h.icon,
                category: h.category,
                title: h.title.clone(),
                subtitle: h.subtitle.clone(),
                kind: h.kind.clone(),
            });
        }
    });

    if crate::design_system::modal_backdrop(ctx, p, "launcher_scrim", true) {
        keep_open = false;
    }
    let vp_h = ctx.content_rect().height();
    let launch_size =
        crate::design_system::clamped_modal_size(ctx, egui::vec2(640.0, 440.0), 300.0, 260.0);
    let top_y = if vp_h < 580.0 { 24.0 } else { 74.0 };
    let list_max_h = (launch_size.y - 104.0).max(120.0);

    egui::Window::new("Quick Launcher")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, egui::vec2(0.0, top_y))
        .fixed_size(launch_size)
        .frame(
            egui::Frame::new()
                .fill(p.bg_card)
                .stroke(Stroke::new(1.0, p.border_strong))
                .corner_radius(CornerRadius::same(crate::design_system::RADIUS_LG))
                .inner_margin(Margin::same(SPACE_MD as i8))
                .shadow(ctx.global_style().visuals.window_shadow),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                draw_icon(ui, Icon::Search, 16.0, p.accent);
                let te = ui.add(
                    egui::TextEdit::singleline(&mut app.launcher.query)
                        .hint_text("Search apps, projects, files, favorites, clipboard, processes…")
                        .frame(egui::Frame::NONE)
                        .desired_width((ui.available_width() - 68.0).max(100.0)),
                );
                if ctx.memory(|m| m.focused().is_none()) {
                    te.request_focus();
                }
                if app.launcher.spotlight_rx.is_some() {
                    ui.spinner();
                }
                kbd_chip(ui, p, "Esc");
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt("quick_launcher_scroll")
                .max_height(list_max_h)
                .show(ui, |ui| {
                    for (idx, h) in hits.iter().enumerate() {
                        let sel = idx == app.launcher.selected_idx;
                        let resp = egui::Frame::new()
                            .fill(if sel {
                                p.accent_soft
                            } else {
                                Color32::TRANSPARENT
                            })
                            .corner_radius(CornerRadius::same(7))
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    draw_icon(
                                        ui,
                                        h.icon,
                                        14.0,
                                        if sel { p.accent } else { p.text_muted },
                                    );
                                    let max_left = (ui.available_width() - 96.0).max(90.0);
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(max_left, 0.0),
                                        Layout::top_down(Align::Min),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.y = 0.0;
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&h.title)
                                                        .size(TEXT_BODY)
                                                        .strong(),
                                                )
                                                .truncate(),
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&h.subtitle)
                                                        .size(TEXT_CAPTION)
                                                        .color(p.text_muted),
                                                )
                                                .truncate(),
                                            );
                                        },
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(h.category)
                                                .size(TEXT_CAPTION)
                                                .color(p.text_muted),
                                        );
                                    });
                                });
                            })
                            .response
                            .interact(egui::Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if sel
                            && ctx.input(|i| {
                                i.key_pressed(egui::Key::ArrowDown)
                                    || i.key_pressed(egui::Key::ArrowUp)
                            })
                        {
                            resp.scroll_to_me(Some(Align::Center));
                        }
                        if resp.hovered() && ctx.input(|i| i.pointer.delta().length_sq() > 0.0) {
                            app.launcher.selected_idx = idx;
                        }
                        if resp.clicked() {
                            chosen = Some(Hit {
                                key: h.key.clone(),
                                score: h.score,
                                icon: h.icon,
                                category: h.category,
                                title: h.title.clone(),
                                subtitle: h.subtitle.clone(),
                                kind: h.kind.clone(),
                            });
                        }
                    }
                    if hits.is_empty() {
                        ui.add_space(40.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(
                                    "No matching results. Type 3+ chars to search files.",
                                )
                                .color(p.text_muted),
                            );
                        });
                    }
                });
            ui.separator();
            ui.horizontal(|ui| {
                kbd_chip(ui, p, "↑↓");
                ui.label(
                    RichText::new("Select")
                        .size(TEXT_CAPTION)
                        .color(p.text_muted),
                );
                kbd_chip(ui, p, "Enter");
                ui.label(RichText::new("Open").size(TEXT_CAPTION).color(p.text_muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if crate::design_system::compact_button(ui, "Close").clicked() {
                        keep_open = false;
                    }
                });
            });
        });

    if let Some(hit) = chosen {
        *app.launcher.usage_counts.entry(hit.key).or_insert(0) += 1;
        if !q.is_empty() {
            app.launcher.recent_queries.retain(|r| r != &q);
            app.launcher.recent_queries.insert(0, q);
            app.launcher.recent_queries.truncate(10);
        }
        match hit.kind {
            LaunchKind::Nav(v) => app.active_view = v,
            LaunchKind::App(p_str) => {
                if let Err(e) = launch_app(&p_str) {
                    app.push_toast(e.to_string(), true);
                }
            }
            LaunchKind::Project(id) => {
                app.selected_project_id = Some(id);
                app.active_view = NavView::Projects;
            }
            LaunchKind::Dir(dir) => {
                app.explorer.navigate_to(dir);
                app.active_view = NavView::Files;
            }
            LaunchKind::SpotlightFile(path) => {
                if let Err(e) = open_with_default(&path) {
                    app.push_toast(e.to_string(), true);
                }
            }
            LaunchKind::Clipboard(txt) => {
                if app.clipboard_watcher.write_text(&txt) {
                    app.push_toast("Copied item back to clipboard.", false);
                } else {
                    app.push_toast("Could not access the macOS clipboard.", true);
                }
            }
            LaunchKind::ProcessFocus(pid) => {
                app.monitor_state.proc_search = pid.to_string();
                app.active_view = NavView::Processes;
            }
            LaunchKind::StartAll => {
                let _ = app.engine.send(EngineCommand::StartAll);
            }
            LaunchKind::StopAll => {
                let _ = app.engine.send(EngineCommand::StopAll);
            }
            LaunchKind::AddProject => app.open_folder_picker_add_project(),
        }
        app.launcher.open = false;
    } else if !keep_open {
        app.launcher.open = false;
    }
}

// =========================================================================
// CLIPBOARD MANAGER
// =========================================================================

pub fn render_clipboard_manager(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    card(p).show(ui, |ui| {
        crate::design_system::header_with_actions(
            ui,
            p,
            "Clipboard History",
            Some("In-memory by default. Password managers & probable secrets are excluded automatically."),
            540.0,
            |ui| {
                if secondary_button(ui, p, Some(Icon::Trash), "Clear Unpinned").clicked() {
                    app.clipboard_store.clear_unpinned();
                    save_clipboard_if_opted_in(app);
                }
                if danger_button(ui, p, Some(Icon::Alert), "Clear All").clicked() {
                    app.clipboard_store.clear_all();
                    save_clipboard_if_opted_in(app);
                }
            },
        );
        ui.add_space(SPACE_SM);
        ui.horizontal_wrapped(|ui| {
            search_field(
                ui,
                p,
                &mut app.clipboard_ui.search,
                "Search clipboard & snippets…",
                260.0,
            );
            let mut cats = vec!["All".to_string()];
            cats.extend(app.clipboard_store.categories());
            for cat in cats {
                let active = (app.clipboard_ui.category.is_empty() && cat == "All")
                    || app.clipboard_ui.category == cat;
                if crate::design_system::filter_chip(ui, p, active, &cat).clicked() {
                    app.clipboard_ui.category = cat;
                }
            }
        });
    });

    ui.add_space(SPACE_SM);

    // Add reusable snippet
    card(p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut app.clipboard_ui.snippet_cat)
                    .hint_text("Snippet tag (e.g. Git)")
                    .desired_width(140.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut app.clipboard_ui.snippet_text)
                    .hint_text("Save a pinned reusable snippet…")
                    .desired_width(300.0),
            );
            if primary_button(ui, p, Some(Icon::Plus), "Add Snippet").clicked()
                && !app.clipboard_ui.snippet_text.trim().is_empty()
            {
                app.clipboard_store.add_snippet(
                    app.clipboard_ui.snippet_cat.clone(),
                    app.clipboard_ui.snippet_text.clone(),
                );
                app.clipboard_ui.snippet_text.clear();
                save_clipboard_if_opted_in(app);
            }
        });
    });

    ui.add_space(SPACE_SM);

    let cat_filter =
        (!app.clipboard_ui.category.is_empty()).then_some(app.clipboard_ui.category.as_str());
    let items: Vec<_> = app
        .clipboard_store
        .search(&app.clipboard_ui.search, cat_filter)
        .into_iter()
        .cloned()
        .collect();

    if items.is_empty() {
        empty_state(
            ui,
            p,
            Icon::Copy,
            "Clipboard history is empty",
            "Copy text in any app (excluding password managers) or add a reusable snippet above.",
            p.info,
            |_| {},
        );
    } else {
        for item in &items {
            card(p).show(ui, |ui| {
                ui.horizontal(|ui| {
                    status_badge(
                        ui,
                        if item.pinned { Icon::Heart } else { Icon::Copy },
                        &item.category,
                        if item.pinned { p.warn } else { p.info },
                    );
                    if let Some(ref src) = item.source_app {
                        ui.label(RichText::new(src).size(TEXT_CAPTION).color(p.text_muted));
                    }
                    ui.label(
                        RichText::new(item.created_at.format("%H:%M:%S").to_string())
                            .monospace()
                            .size(TEXT_CAPTION)
                            .color(p.text_muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, p, Icon::Trash, "Delete item", Some(p.err)).clicked() {
                            app.clipboard_store.delete(&item.id);
                            save_clipboard_if_opted_in(app);
                        }
                        if icon_button(
                            ui,
                            p,
                            Icon::Heart,
                            if item.pinned { "Unpin" } else { "Pin" },
                            item.pinned.then_some(p.warn),
                        )
                        .clicked()
                        {
                            app.clipboard_store.toggle_pin(&item.id);
                            save_clipboard_if_opted_in(app);
                        }
                        if primary_button(ui, p, Some(Icon::Copy), "Copy").clicked() {
                            if app.clipboard_watcher.write_text(&item.content) {
                                app.push_toast("Copied to clipboard.", false);
                            } else {
                                app.push_toast("Could not access the macOS clipboard.", true);
                            }
                        }
                    });
                });
                let preview: String = item.content.chars().take(280).collect();
                ui.label(RichText::new(preview).monospace().size(TEXT_MONO));
            });
            ui.add_space(SPACE_XS);
        }
    }

    // Privacy controls
    ui.add_space(SPACE_SM);
    card(p).show(ui, |ui| {
        section_header(ui, p, "Clipboard Privacy", None);
        ui.add_space(SPACE_XS);
        let mut changed = false;
        form_row(
            ui,
            p,
            "Capture clipboard changes",
            "Only polls while DevPanel is running; skips password managers automatically.",
            |ui| {
                changed |= ui
                    .checkbox(&mut app.clipboard_store.settings.enabled, "")
                    .changed();
            },
        );
        form_row(
            ui,
            p,
            "Persist history locally (opt-in)",
            "Disabled by default. Stores history in 0600 JSON only if you explicitly enable it.",
            |ui| {
                changed |= ui
                    .checkbox(
                        &mut app.clipboard_store.settings.persist_to_disk_opted_in,
                        "",
                    )
                    .changed();
            },
        );
        form_row(
            ui,
            p,
            "Retention (hours, 0 = session only)",
            "Unpinned items expire automatically.",
            |ui| {
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut app.clipboard_store.settings.retention_hours)
                            .range(0..=720),
                    )
                    .changed();
            },
        );
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut app.clipboard_ui.new_excluded_bundle)
                    .hint_text("Exclude bundle ID (e.g. com.example.vault)")
                    .desired_width(280.0),
            );
            if secondary_button(ui, p, Some(Icon::Plus), "Exclude").clicked()
                && !app.clipboard_ui.new_excluded_bundle.trim().is_empty()
            {
                app.clipboard_store
                    .settings
                    .excluded_bundle_ids
                    .push(app.clipboard_ui.new_excluded_bundle.trim().to_string());
                app.clipboard_ui.new_excluded_bundle.clear();
                changed = true;
            }
        });
        if changed {
            save_clipboard_if_opted_in(app);
            if let Some(ref snap) = app.snap {
                let mut cfg = snap.config.clone();
                cfg.clipboard = app.clipboard_store.settings.clone();
                let _ = app
                    .engine
                    .send(EngineCommand::UpdateAppConfig { config: cfg });
            }
        }
    });
}

fn save_clipboard_if_opted_in(app: &DevPanelApp) {
    if let Some(ref snap) = app.snap {
        let _ = app
            .clipboard_store
            .save_if_opted_in(&snap.paths.clipboard_file);
    }
}

// =========================================================================
// APPLICATION MANAGER (with Safe Trash Uninstaller)
// =========================================================================

pub fn render_apps_manager(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    app.apps_state.ensure_loaded();
    app.apps_state.poll();

    card(p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            search_field(
                ui,
                p,
                &mut app.apps_state.search,
                "Search installed apps…",
                260.0,
            );
            ui.checkbox(&mut app.apps_state.show_system, "Show System Apps");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if secondary_button(ui, p, Some(Icon::Refresh), "Rescan").clicked() {
                    app.apps_state.refresh();
                }
                status_badge(
                    ui,
                    Icon::Sparkle,
                    &format!("{} apps", app.apps_state.apps.len()),
                    p.info,
                );
            });
        });
    });

    ui.add_space(SPACE_SM);

    if !app.apps_state.loaded {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Discovering installed macOS applications…");
        });
        return;
    }

    let q = app.apps_state.search.to_lowercase();
    let list: Vec<InstalledApp> = app
        .apps_state
        .apps
        .iter()
        .filter(|a| app.apps_state.show_system || !a.is_system_app)
        .filter(|a| {
            q.is_empty()
                || a.name.to_lowercase().contains(&q)
                || a.bundle_id
                    .as_deref()
                    .is_some_and(|b| b.to_lowercase().contains(&q))
        })
        .cloned()
        .collect();

    for a in list {
        let initial = a
            .name
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase().to_string())
            .unwrap_or_else(|| "A".into());
        card(p).show(ui, |ui| {
            let render_app_info = |ui: &mut Ui| {
                ui.horizontal(|ui| {
                    let (ir, _) =
                        ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
                    ui.painter().rect_filled(
                        ir,
                        CornerRadius::same(8),
                        if a.is_system_app {
                            p.bg_elevated
                        } else {
                            p.accent_soft
                        },
                    );
                    ui.painter().text(
                        ir.center(),
                        Align2::CENTER_CENTER,
                        &initial,
                        egui::FontId::proportional(15.0),
                        if a.is_system_app {
                            p.text_secondary
                        } else {
                            p.accent
                        },
                    );
                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(&a.name).size(TEXT_SECTION).strong());
                            if let Some(ref v) = a.version {
                                status_badge(ui, Icon::Info, &format!("v{v}"), p.info);
                            }
                            if a.is_system_app {
                                status_badge(ui, Icon::Shield, "macOS", p.text_muted);
                            }
                            if let Some(sz) = a.size_bytes {
                                status_badge(ui, Icon::Cpu, &format_bytes(sz), p.ok);
                            }
                        });
                        let meta = format!(
                            "{}  ·  {}",
                            a.bundle_id.as_deref().unwrap_or("no bundle id"),
                            a.path.display()
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(&meta)
                                    .monospace()
                                    .size(TEXT_CAPTION)
                                    .color(p.text_muted),
                            )
                            .truncate(),
                        )
                        .on_hover_text(meta);
                        if !a.associated_extensions.is_empty() {
                            let exts = format!("Files: {}", a.associated_extensions.join(", "));
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&exts)
                                        .size(TEXT_CAPTION)
                                        .color(p.text_secondary),
                                )
                                .truncate(),
                            )
                            .on_hover_text(exts);
                        }
                    });
                });
            };
            let render_app_btns = |ui: &mut Ui, app: &mut DevPanelApp| {
                if primary_button(ui, p, Some(Icon::Play), "Launch").clicked()
                    && let Err(e) = launch_app(&a.path.to_string_lossy())
                {
                    app.push_toast(e.to_string(), true);
                }
                if icon_button(ui, p, Icon::Folder, "Open folder in Finder", None).clicked()
                    && let Err(e) = reveal_in_finder(&a.path)
                {
                    app.push_toast(e.to_string(), true);
                }
                if secondary_button(ui, p, Some(Icon::Cpu), "Size").clicked() {
                    app.apps_state.compute_size(a.path.clone());
                }
                if !a.is_system_app
                    && danger_button(ui, p, Some(Icon::Trash), "Uninstall…").clicked()
                {
                    let leftovers = find_app_leftovers(&a);
                    app.apps_state.uninstall_modal = Some((a.clone(), leftovers, true));
                }
            };
            if ui.available_width() >= 720.0 {
                ui.horizontal(|ui| {
                    let max_left = (ui.available_width() - 320.0).max(200.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(max_left, 0.0),
                        Layout::top_down(Align::Min),
                        render_app_info,
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.horizontal_wrapped(|ui| render_app_btns(ui, app));
                    });
                });
            } else {
                render_app_info(ui);
                ui.add_space(SPACE_XS);
                ui.horizontal_wrapped(|ui| render_app_btns(ui, app));
            }
        });
        ui.add_space(SPACE_XS);
    }

    // Safe Uninstall Preview Modal
    if let Some((target_app, mut leftovers, mut include_bundle)) =
        app.apps_state.uninstall_modal.take()
    {
        let mut keep = true;
        let mut close_now = false;
        let modal_size = crate::design_system::clamped_modal_size(
            ui.ctx(),
            egui::vec2(580.0, 400.0),
            300.0,
            240.0,
        );
        let _ = crate::design_system::modal_backdrop(ui.ctx(), p, "uninstall_scrim", false);
        egui::Window::new(format!("Safe Uninstall — {}", target_app.name))
            .open(&mut keep)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .fixed_size(modal_size)
            .show(ui.ctx(), |ui| {
                subtle_panel(p).show(ui, |ui| {
                    ui.label(
                        RichText::new(
                            "Preview before removal: selected items will be moved to macOS Trash (never permanently deleted). Shared libraries and user documents are never scanned.",
                        )
                        .size(TEXT_META)
                        .color(p.text_secondary),
                    );
                });
                ui.checkbox(
                    &mut include_bundle,
                    format!("Move app bundle to Trash: {}", target_app.path.display()),
                );
                ui.separator();
                if leftovers.is_empty() {
                    ui.label(
                        RichText::new("No high-confidence user-scoped leftover files detected.")
                            .size(TEXT_META)
                            .color(p.text_muted),
                    );
                } else {
                    egui::ScrollArea::vertical().max_height(190.0).show(ui, |ui| {
                        for item in &mut leftovers {
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut item.selected, "");
                                status_badge(ui, Icon::Info, &item.category, p.info);
                                status_badge(
                                    ui,
                                    Icon::Shield,
                                    item.confidence.label(),
                                    p.warn,
                                );
                                ui.label(RichText::new(format_bytes(item.size_bytes)).monospace());
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(item.path.display().to_string())
                                            .monospace()
                                            .size(TEXT_CAPTION),
                                    )
                                    .truncate(),
                                );
                            });
                        }
                    });
                }
                ui.horizontal(|ui| {
                    if danger_button(ui, p, Some(Icon::Trash), "Move Selected to Trash").clicked() {
                        let sel: Vec<PathBuf> = leftovers
                            .iter()
                            .filter(|l| l.selected)
                            .map(|l| l.path.clone())
                            .collect();
                        match uninstall_to_trash(&target_app, &sel, include_bundle, true) {
                            Ok(n) => {
                                app.push_toast(format!("Moved {n} item(s) to Trash."), false);
                                app.apps_state.refresh();
                            }
                            Err(e) => app.push_toast(e.to_string(), true),
                        }
                        close_now = true;
                    }
                    if secondary_button(ui, p, None, "Cancel").clicked() {
                        close_now = true;
                    }
                });
            });
        if keep && !close_now {
            app.apps_state.uninstall_modal = Some((target_app, leftovers, include_bundle));
        }
    }
}

// =========================================================================
// WORKSPACE MANAGER
// =========================================================================

pub fn render_workspaces(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    if !app.workspaces_state.loaded
        && let Some(ref snap) = app.snap
    {
        app.workspaces_state.config = WorkspacesConfig::load(&snap.paths.workspaces_file);
        app.workspaces_state.loaded = true;
    }

    subtle_panel(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            draw_icon(ui, Icon::Info, 14.0, p.info);
            ui.label(
                RichText::new(
                    "App launching works without extra permissions. Window-position restoration requires macOS Accessibility permission and is kept distinct from launching.",
                )
                .size(TEXT_META)
                .color(p.text_secondary),
            );
        });
    });

    ui.add_space(SPACE_SM);

    let list = app.workspaces_state.config.workspaces.clone();
    for ws in list {
        card(p).show(ui, |ui| {
            let render_ws_info = |ui: &mut Ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&ws.name).size(TEXT_SECTION).strong());
                    if ws.is_template {
                        status_badge(ui, Icon::Sparkle, "Template", p.accent);
                    }
                });
                ui.label(
                    RichText::new(&ws.description)
                        .size(TEXT_META)
                        .color(p.text_secondary),
                );
                let meta = format!(
                    "Apps: {}  ·  URLs: {}",
                    ws.apps.join(", "),
                    ws.urls.join(", ")
                );
                ui.add(
                    egui::Label::new(RichText::new(&meta).size(TEXT_CAPTION).color(p.text_muted))
                        .truncate(),
                )
                .on_hover_text(meta);
            };
            let render_ws_btns = |ui: &mut Ui, app: &mut DevPanelApp| {
                if primary_button(ui, p, Some(Icon::Play), "Launch Workspace").clicked() {
                    let rep = launch_workspace(&ws);
                    app.push_toast(
                        format!(
                            "Launched {} item(s) ({} skipped).",
                            rep.launched.len(),
                            rep.skipped_or_failed.len()
                        ),
                        !rep.skipped_or_failed.is_empty() && rep.launched.is_empty(),
                    );
                    app.workspaces_state.last_report = Some(rep);
                }
                if !ws.is_template
                    && icon_button(ui, p, Icon::Trash, "Delete workspace", Some(p.err)).clicked()
                {
                    app.workspaces_state
                        .config
                        .workspaces
                        .retain(|w| w.id != ws.id);
                    save_workspaces(app);
                }
            };
            if ui.available_width() >= 620.0 {
                ui.horizontal(|ui| {
                    let max_left = (ui.available_width() - 210.0).max(180.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(max_left, 0.0),
                        Layout::top_down(Align::Min),
                        render_ws_info,
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.horizontal_wrapped(|ui| render_ws_btns(ui, app));
                    });
                });
            } else {
                render_ws_info(ui);
                ui.add_space(SPACE_XS);
                ui.horizontal_wrapped(|ui| render_ws_btns(ui, app));
            }
        });
        ui.add_space(SPACE_XS);
    }

    if let Some(ref rep) = app.workspaces_state.last_report {
        card(p).show(ui, |ui| {
            section_header(ui, p, "Last Launch Report", None);
            for l in &rep.launched {
                ui.horizontal(|ui| {
                    draw_icon(ui, Icon::Check, 13.0, p.ok);
                    ui.label(RichText::new(l).size(TEXT_META).color(p.ok));
                });
            }
            for s in &rep.skipped_or_failed {
                ui.horizontal(|ui| {
                    draw_icon(ui, Icon::Alert, 13.0, p.warn);
                    ui.label(RichText::new(s).size(TEXT_META).color(p.warn));
                });
            }
        });
        ui.add_space(SPACE_SM);
    }

    // Create Workspace
    card(p).show(ui, |ui| {
        section_header(ui, p, "Create Custom Workspace", None);
        ui.add_space(SPACE_XS);
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut app.workspaces_state.new_name)
                    .hint_text("Workspace name")
                    .desired_width(180.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut app.workspaces_state.new_desc)
                    .hint_text("Short description")
                    .desired_width(240.0),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut app.workspaces_state.new_apps)
                    .hint_text("Apps (comma-separated)")
                    .desired_width(240.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut app.workspaces_state.new_urls)
                    .hint_text("URLs (comma-separated)")
                    .desired_width(240.0),
            );
            if primary_button(ui, p, Some(Icon::Plus), "Save Workspace").clicked()
                && !app.workspaces_state.new_name.trim().is_empty()
            {
                let ws = WorkspaceProfile {
                    id: format!("ws-{}", Uuid::new_v4().simple()),
                    name: app.workspaces_state.new_name.trim().to_string(),
                    description: app.workspaces_state.new_desc.trim().to_string(),
                    apps: app
                        .workspaces_state
                        .new_apps
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect(),
                    project_dirs: app
                        .current_project()
                        .map(|pr| vec![pr.root_path.clone()])
                        .unwrap_or_default(),
                    open_terminal_dirs: Vec::new(),
                    urls: app
                        .workspaces_state
                        .new_urls
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect(),
                    preferred_ide: (!app.workspaces_state.new_ide.trim().is_empty())
                        .then(|| app.workspaces_state.new_ide.trim().to_string()),
                    start_profile_id: None,
                    window_hints: Vec::new(),
                    is_template: false,
                };
                app.workspaces_state.config.workspaces.push(ws);
                app.workspaces_state.new_name.clear();
                app.workspaces_state.new_desc.clear();
                save_workspaces(app);
                app.push_toast("Saved workspace profile.", false);
            }
        });
    });
}

fn save_workspaces(app: &DevPanelApp) {
    if let Some(ref snap) = app.snap {
        let _ = app
            .workspaces_state
            .config
            .save(&snap.paths.workspaces_file);
    }
}
