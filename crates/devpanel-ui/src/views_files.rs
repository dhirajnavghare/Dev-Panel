//! Windows Explorer / Finder hybrid File Explorer view.
//! Supports tabs, optional dual-pane navigation, breadcrumbs, editable absolute path bar,
//! list & grid modes, sorting, hidden files, filters, recursive search, multi-selection,
//! Copy/Cut/Paste/Rename/Duplicate/New File/New Folder/Trash, copy-path menu, Open With,
//! Quick Look, IDE/Terminal launch, metadata & permissions inspector, and folder size calc.

use crate::app::DevPanelApp;
use crate::design_system::{
    Icon, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_META, TEXT_MONO, TEXT_SECTION, card,
    danger_button, draw_icon, empty_state, icon_button, primary_button, search_field,
    secondary_button, status_badge, subtle_panel,
};
use crate::theme::{Palette, format_bytes};
use devpanel_core::files::{
    DirEntryInfo, ExplorerTab, FileClipboard, FileClipboardOp, ListDirOptions, PathCopyFormat,
    SortField, ViewMode, breadcrumbs, calculate_dir_size, copy_items_to_dir, create_dir,
    create_file, duplicate_item, format_path, list_dir, move_items_to_dir, rename_item,
    search_files, trash_items,
};
use devpanel_core::macos_native::{
    IdeCandidate, detect_installed_ides, discover_open_with_apps, open_in_terminal,
    open_quick_look, open_with_app, open_with_default, reveal_in_finder,
};
use devpanel_core::runtime::EngineCommand;
use egui::{Align, Layout, RichText, Ui};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};

pub struct FileExplorerState {
    pub tabs: Vec<ExplorerTab>,
    pub active_tab: usize,
    pub dual_pane: bool,
    pub secondary_tab: ExplorerTab,
    pub path_input: String,
    pub secondary_path_input: String,
    pub opts: ListDirOptions,
    pub entries: Vec<DirEntryInfo>,
    pub secondary_entries: Vec<DirEntryInfo>,
    pub last_error: Option<String>,
    pub clipboard: Option<FileClipboard>,
    pub inspector_entry: Option<DirEntryInfo>,
    pub new_item_name: String,
    pub rename_target: Option<PathBuf>,
    pub rename_input: String,
    pub confirm_trash: Option<Vec<PathBuf>>,
    pub ext_filter_input: String,
    pub recursive_mode: bool,
    pub search_cancel: Option<Arc<AtomicBool>>,
    pub search_rx: Option<Receiver<Vec<DirEntryInfo>>>,
    pub size_cancel: Option<Arc<AtomicBool>>,
    pub size_rx: Option<Receiver<(PathBuf, u64, usize)>>,
    pub folder_sizes: std::collections::BTreeMap<PathBuf, (u64, usize)>,
    pub ides: Vec<IdeCandidate>,
    pub open_with_apps: Vec<IdeCandidate>,
    pub open_with_rx: Option<Receiver<Vec<IdeCandidate>>>,
    pub show_open_with_for: Option<PathBuf>,
    pub dirty: bool,
}

impl Default for FileExplorerState {
    fn default() -> Self {
        let home = directories::BaseDirs::new()
            .map(|b| b.home_dir().to_owned())
            .unwrap_or_else(|| PathBuf::from("/"));
        let path_str = home.to_string_lossy().into_owned();
        Self {
            tabs: vec![ExplorerTab::new("tab-1", home.clone())],
            active_tab: 0,
            dual_pane: false,
            secondary_tab: ExplorerTab::new("sec", home),
            path_input: path_str.clone(),
            secondary_path_input: path_str,
            opts: ListDirOptions::default(),
            entries: Vec::new(),
            secondary_entries: Vec::new(),
            last_error: None,
            clipboard: None,
            inspector_entry: None,
            new_item_name: String::new(),
            rename_target: None,
            rename_input: String::new(),
            confirm_trash: None,
            ext_filter_input: String::new(),
            recursive_mode: false,
            search_cancel: None,
            search_rx: None,
            size_cancel: None,
            size_rx: None,
            folder_sizes: std::collections::BTreeMap::new(),
            ides: detect_installed_ides(),
            open_with_apps: Vec::new(),
            open_with_rx: None,
            show_open_with_for: None,
            dirty: true,
        }
    }
}

impl FileExplorerState {
    pub fn current_dir(&self) -> PathBuf {
        self.tabs
            .get(self.active_tab)
            .map(|t| t.current_dir.clone())
            .unwrap_or_else(|| PathBuf::from("/"))
    }

    pub fn navigate_to(&mut self, dir: PathBuf) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.navigate(dir.clone());
            self.path_input = dir.to_string_lossy().into_owned();
            self.recursive_mode = false;
            self.dirty = true;
        }
    }

    pub fn refresh(&mut self) {
        if let Some(c) = self.search_cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
        self.search_rx = None;
        self.opts.ext_filter = (!self.ext_filter_input.trim().is_empty())
            .then(|| self.ext_filter_input.trim().to_string());
        let dir = self.current_dir();
        match list_dir(&dir, &self.opts) {
            Ok(list) => {
                self.entries = list;
                self.last_error = None;
            }
            Err(e) => {
                self.entries.clear();
                self.last_error = Some(e.to_string());
            }
        }
        if self.dual_pane {
            let sdir = self.secondary_tab.current_dir.clone();
            match list_dir(&sdir, &self.opts) {
                Ok(list) => {
                    self.secondary_entries = list;
                }
                Err(e) => {
                    self.secondary_entries.clear();
                    if self.last_error.is_none() {
                        self.last_error = Some(format!("Secondary pane: {e}"));
                    }
                }
            }
        }
        self.dirty = false;
    }

    fn poll_async(&mut self) {
        if let Some(ref rx) = self.search_rx {
            match rx.try_recv() {
                Ok(res) => {
                    self.entries = res;
                    self.search_rx = None;
                    self.search_cancel = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.search_rx = None;
                    self.search_cancel = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(ref rx) = self.size_rx {
            match rx.try_recv() {
                Ok((path, bytes, files)) => {
                    self.folder_sizes.insert(path, (bytes, files));
                    self.size_rx = None;
                    self.size_cancel = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.size_rx = None;
                    self.size_cancel = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(ref rx) = self.open_with_rx {
            match rx.try_recv() {
                Ok(apps) => {
                    self.open_with_apps = apps;
                    self.open_with_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.open_with_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    fn start_recursive_search(&mut self) {
        if let Some(c) = self.search_cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_clone = cancel.clone();
        let root = self.current_dir();
        let q = self.opts.search.clone();
        let hidden = self.opts.show_hidden;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = search_files(&root, &q, 200, hidden, &cancel_clone);
            let _ = tx.send(res);
        });
        self.search_cancel = Some(cancel);
        self.search_rx = Some(rx);
        self.recursive_mode = true;
    }

    fn start_folder_size(&mut self, dir: PathBuf) {
        if let Some(c) = self.size_cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let c_clone = cancel.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            if let Ok((bytes, files)) = calculate_dir_size(&dir, &c_clone) {
                let _ = tx.send((dir, bytes, files));
            }
        });
        self.size_cancel = Some(cancel);
        self.size_rx = Some(rx);
    }
}

pub fn render_file_explorer(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    app.explorer.poll_async();
    if app.explorer.dirty {
        app.explorer.refresh();
    }

    let project_root = app.current_project().map(|pr| pr.root_path.clone());
    let fav_dirs = app
        .snap
        .as_ref()
        .map(|s| s.config.favorite_dirs.clone())
        .unwrap_or_default();

    // --- Tab strip + Dual-pane toggle ---
    ui.horizontal_wrapped(|ui| {
        let mut close_idx = None;
        for (i, tab) in app.explorer.tabs.iter().enumerate() {
            let label = tab
                .current_dir
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("/");
            let active = i == app.explorer.active_tab;
            let tab_resp = ui
                .horizontal(|ui| {
                    draw_icon(
                        ui,
                        Icon::Folder,
                        13.0,
                        if active { p.accent } else { p.text_muted },
                    );
                    ui.selectable_label(active, label)
                })
                .inner;
            if tab_resp.clicked() {
                app.explorer.active_tab = i;
                app.explorer.path_input = tab.current_dir.to_string_lossy().into_owned();
                app.explorer.dirty = true;
            }
            if app.explorer.tabs.len() > 1
                && icon_button(ui, p, Icon::Close, "Close tab", None).clicked()
            {
                close_idx = Some(i);
            }
        }
        if let Some(i) = close_idx {
            app.explorer.tabs.remove(i);
            app.explorer.active_tab = app.explorer.active_tab.min(app.explorer.tabs.len() - 1);
            app.explorer.path_input = app.explorer.current_dir().to_string_lossy().into_owned();
            app.explorer.dirty = true;
        }
        if icon_button(ui, p, Icon::Plus, "New Explorer tab", None).clicked() {
            let dir = app.explorer.current_dir();
            let id = format!("tab-{}", uuid::Uuid::new_v4().simple());
            app.explorer.tabs.push(ExplorerTab::new(id, dir.clone()));
            app.explorer.active_tab = app.explorer.tabs.len() - 1;
            app.explorer.path_input = dir.to_string_lossy().into_owned();
            app.explorer.dirty = true;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if secondary_button(
                ui,
                p,
                Some(Icon::Layers),
                if app.explorer.dual_pane {
                    "Single Pane"
                } else {
                    "Dual Pane"
                },
            )
            .clicked()
            {
                app.explorer.dual_pane = !app.explorer.dual_pane;
                app.explorer.dirty = true;
            }
            let vm = app.explorer.tabs[app.explorer.active_tab].view_mode;
            if secondary_button(
                ui,
                p,
                Some(Icon::Overview),
                if vm == ViewMode::List { "Grid" } else { "List" },
            )
            .clicked()
            {
                app.explorer.tabs[app.explorer.active_tab].view_mode = if vm == ViewMode::List {
                    ViewMode::Grid
                } else {
                    ViewMode::List
                };
            }
        });
    });

    ui.add_space(SPACE_XS);

    // --- Navigation & Editable Path Bar + Breadcrumbs ---
    card(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            let can_back = !app.explorer.tabs[app.explorer.active_tab]
                .back_stack
                .is_empty();
            let can_fwd = !app.explorer.tabs[app.explorer.active_tab]
                .forward_stack
                .is_empty();
            let can_up = app.explorer.current_dir().parent().is_some();

            ui.add_enabled_ui(can_back, |ui| {
                if icon_button(ui, p, Icon::ArrowLeft, "Back", None).clicked()
                    && app.explorer.tabs[app.explorer.active_tab].go_back()
                {
                    let d = app.explorer.current_dir();
                    app.explorer.path_input = d.to_string_lossy().into_owned();
                    app.explorer.dirty = true;
                }
            });
            ui.add_enabled_ui(can_fwd, |ui| {
                if icon_button(ui, p, Icon::ArrowRight, "Forward", None).clicked()
                    && app.explorer.tabs[app.explorer.active_tab].go_forward()
                {
                    let d = app.explorer.current_dir();
                    app.explorer.path_input = d.to_string_lossy().into_owned();
                    app.explorer.dirty = true;
                }
            });
            ui.add_enabled_ui(can_up, |ui| {
                if icon_button(ui, p, Icon::ArrowUp, "Parent directory", None).clicked()
                    && app.explorer.tabs[app.explorer.active_tab].go_parent()
                {
                    let d = app.explorer.current_dir();
                    app.explorer.path_input = d.to_string_lossy().into_owned();
                    app.explorer.dirty = true;
                }
            });
            if icon_button(ui, p, Icon::Refresh, "Refresh", None).clicked() {
                app.explorer.dirty = true;
            }

            let resp = ui.add(
                egui::TextEdit::singleline(&mut app.explorer.path_input)
                    .font(egui::TextStyle::Monospace)
                    .hint_text("Absolute path (paste & press Enter)…")
                    .desired_width((ui.available_width() - 148.0).clamp(110.0, 900.0)),
            );
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let target = PathBuf::from(app.explorer.path_input.trim());
                if target.is_dir() {
                    app.explorer.navigate_to(target.clone());
                    record_recent_dir(app, target);
                } else {
                    app.push_toast(format!("Not a directory: {}", target.display()), true);
                }
            }

            let cur = app.explorer.current_dir();
            let is_fav = fav_dirs.contains(&cur);
            if icon_button(
                ui,
                p,
                Icon::Star,
                if is_fav {
                    "Remove favorite directory"
                } else {
                    "Favorite this directory"
                },
                is_fav.then_some(p.warn),
            )
            .clicked()
            {
                toggle_favorite_dir(app, cur.clone());
            }
            if icon_button(ui, p, Icon::Copy, "Copy directory path", None).clicked() {
                app.copy_with_feedback(
                    ui.ctx(),
                    "exp_dir",
                    cur.to_string_lossy().into_owned(),
                    "Copied directory path.",
                );
            }
            if icon_button(ui, p, Icon::Terminal, "Open Terminal here", None).clicked()
                && let Err(e) = open_in_terminal(&cur)
            {
                app.push_toast(e.to_string(), true);
            }
            if icon_button(ui, p, Icon::Folder, "Reveal in Finder", None).clicked()
                && let Err(e) = reveal_in_finder(&cur)
            {
                app.push_toast(e.to_string(), true);
            }
        });

        // Breadcrumbs
        ui.horizontal_wrapped(|ui| {
            let cur = app.explorer.current_dir();
            for (i, (label, path)) in breadcrumbs(&cur).into_iter().enumerate() {
                if i > 0 {
                    draw_icon(ui, Icon::ChevronRight, 11.0, p.text_muted);
                }
                if ui.small_button(label).clicked() {
                    app.explorer.navigate_to(path.clone());
                    record_recent_dir(app, path);
                }
            }
        });

        // Filter & Sort Toolbar
        ui.horizontal_wrapped(|ui| {
            let prev_q = app.explorer.opts.search.clone();
            search_field(
                ui,
                p,
                &mut app.explorer.opts.search,
                "Filter current folder…",
                180.0,
            );
            if app.explorer.opts.search != prev_q && !app.explorer.recursive_mode {
                app.explorer.dirty = true;
            }
            if secondary_button(ui, p, Some(Icon::Search), "Deep Search").clicked() {
                if app.explorer.opts.search.trim().is_empty() {
                    app.explorer.recursive_mode = false;
                    app.explorer.dirty = true;
                } else {
                    app.explorer.start_recursive_search();
                }
            }
            if ui
                .add(
                    egui::TextEdit::singleline(&mut app.explorer.ext_filter_input)
                        .hint_text("ext (e.g. rs)")
                        .desired_width(88.0),
                )
                .changed()
            {
                app.explorer.dirty = true;
            }
            if ui
                .checkbox(&mut app.explorer.opts.show_hidden, "Hidden")
                .changed()
            {
                app.explorer.dirty = true;
            }
            for (sf, lbl) in [
                (SortField::Name, "Name"),
                (SortField::Size, "Size"),
                (SortField::Type, "Type"),
                (SortField::Modified, "Modified"),
            ] {
                let sel = app.explorer.opts.sort_by == sf;
                if ui.selectable_label(sel, lbl).clicked() {
                    if sel {
                        app.explorer.opts.ascending = !app.explorer.opts.ascending;
                    } else {
                        app.explorer.opts.sort_by = sf;
                        app.explorer.opts.ascending = true;
                    }
                    app.explorer.dirty = true;
                }
            }
        });
    });

    ui.add_space(SPACE_XS);

    // --- Quick Action & File Ops Bar ---
    subtle_panel(p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut app.explorer.new_item_name)
                    .hint_text("New file or folder name…")
                    .desired_width(180.0),
            );
            if secondary_button(ui, p, Some(Icon::Plus), "New File").clicked() {
                let cur = app.explorer.current_dir();
                match create_file(&cur, &app.explorer.new_item_name) {
                    Ok(_) => {
                        app.explorer.new_item_name.clear();
                        app.explorer.dirty = true;
                    }
                    Err(e) => app.push_toast(e.to_string(), true),
                }
            }
            if secondary_button(ui, p, Some(Icon::Folder), "New Folder").clicked() {
                let cur = app.explorer.current_dir();
                match create_dir(&cur, &app.explorer.new_item_name) {
                    Ok(_) => {
                        app.explorer.new_item_name.clear();
                        app.explorer.dirty = true;
                    }
                    Err(e) => app.push_toast(e.to_string(), true),
                }
            }

            let selected: Vec<PathBuf> = app.explorer.tabs[app.explorer.active_tab]
                .selected
                .iter()
                .cloned()
                .collect();
            if !selected.is_empty() {
                status_badge(
                    ui,
                    Icon::Check,
                    &format!("{} selected", selected.len()),
                    p.accent,
                );
                if secondary_button(ui, p, Some(Icon::Copy), "Copy").clicked() {
                    app.explorer.clipboard = Some(FileClipboard {
                        op: FileClipboardOp::Copy,
                        paths: selected.clone(),
                    });
                    app.push_toast(format!("Copied {} item(s).", selected.len()), false);
                }
                if secondary_button(ui, p, Some(Icon::Edit), "Cut").clicked() {
                    app.explorer.clipboard = Some(FileClipboard {
                        op: FileClipboardOp::Cut,
                        paths: selected.clone(),
                    });
                    app.push_toast(format!("Cut {} item(s).", selected.len()), false);
                }
                if danger_button(ui, p, Some(Icon::Trash), "Move to Trash").clicked() {
                    app.explorer.confirm_trash = Some(selected.clone());
                }
            }
            if let Some(clip) = app.explorer.clipboard.clone()
                && primary_button(
                    ui,
                    p,
                    Some(Icon::Check),
                    &format!(
                        "Paste {} ({})",
                        clip.paths.len(),
                        if clip.op == FileClipboardOp::Copy {
                            "Copy"
                        } else {
                            "Move"
                        }
                    ),
                )
                .clicked()
            {
                let dest = app.explorer.current_dir();
                let res = match clip.op {
                    FileClipboardOp::Copy => copy_items_to_dir(&clip.paths, &dest),
                    FileClipboardOp::Cut => move_items_to_dir(&clip.paths, &dest),
                };
                match res {
                    Ok(done) => {
                        if clip.op == FileClipboardOp::Cut {
                            app.explorer.clipboard = None;
                        }
                        app.explorer.dirty = true;
                        app.push_toast(format!("Pasted {} item(s).", done.len()), false);
                    }
                    Err(e) => app.push_toast(e.to_string(), true),
                }
            }
        });
    });

    if !fav_dirs.is_empty() {
        ui.add_space(SPACE_XS);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Favorites:")
                    .size(TEXT_CAPTION)
                    .color(p.text_muted),
            );
            for fav in &fav_dirs {
                let name = fav.file_name().and_then(|n| n.to_str()).unwrap_or("/");
                if secondary_button(ui, p, Some(Icon::Star), name).clicked() {
                    app.explorer.navigate_to(fav.clone());
                }
            }
        });
    }

    ui.add_space(SPACE_SM);

    if let Some(ref err) = app.explorer.last_error {
        crate::design_system::error_banner(
            ui,
            p,
            "Unable to read directory",
            err,
            "Verify the folder exists and grant Files & Folders access in macOS Settings if needed.",
            None,
            "exp_err",
        );
        return;
    }

    // --- Main Listing (Single or Responsive Dual-Pane: stacks vertically below 780pt) ---
    let entries = app.explorer.entries.clone();
    if app.explorer.dual_pane {
        let sec_entries = app.explorer.secondary_entries.clone();
        crate::design_system::responsive_two_col(
            ui,
            780.0,
            app,
            |ui, app| render_pane_list(app, ui, p, &entries, project_root.as_deref(), false),
            |ui, app| render_secondary_pane(app, ui, p, &sec_entries),
        );
    } else {
        render_pane_list(app, ui, p, &entries, project_root.as_deref(), false);
    }

    // --- Inspector Panel ---
    if let Some(info) = app.explorer.inspector_entry.clone() {
        ui.add_space(SPACE_SM);
        render_inspector(app, ui, p, &info, project_root.as_deref());
    }

    // --- Confirm Move to Trash ---
    if let Some(paths) = app.explorer.confirm_trash.clone() {
        egui::Window::new("Move to Trash")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ui.ctx(), |ui| {
                ui.label(
                    RichText::new(format!(
                        "Move {} selected item(s) to macOS Trash?",
                        paths.len()
                    ))
                    .size(TEXT_BODY)
                    .strong(),
                );
                for pt in paths.iter().take(6) {
                    ui.label(
                        RichText::new(pt.display().to_string())
                            .monospace()
                            .size(TEXT_CAPTION)
                            .color(p.text_muted),
                    );
                }
                ui.add_space(SPACE_SM);
                ui.horizontal(|ui| {
                    if danger_button(ui, p, Some(Icon::Trash), "Move to Trash").clicked() {
                        match trash_items(&paths) {
                            Ok(n) => {
                                app.push_toast(format!("Moved {n} item(s) to Trash."), false);
                                app.explorer.tabs[app.explorer.active_tab].selected.clear();
                                app.explorer.inspector_entry = None;
                                app.explorer.dirty = true;
                            }
                            Err(e) => app.push_toast(e.to_string(), true),
                        }
                        app.explorer.confirm_trash = None;
                    }
                    if secondary_button(ui, p, None, "Cancel").clicked() {
                        app.explorer.confirm_trash = None;
                    }
                });
            });
    }

    // --- Rename Dialog ---
    if let Some(target) = app.explorer.rename_target.clone() {
        egui::Window::new("Rename Item")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ui.ctx(), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut app.explorer.rename_input).desired_width(300.0),
                );
                ui.horizontal(|ui| {
                    if primary_button(ui, p, Some(Icon::Check), "Rename").clicked() {
                        match rename_item(&target, &app.explorer.rename_input) {
                            Ok(_) => {
                                app.explorer.dirty = true;
                                app.explorer.rename_target = None;
                            }
                            Err(e) => app.push_toast(e.to_string(), true),
                        }
                    }
                    if secondary_button(ui, p, None, "Cancel").clicked() {
                        app.explorer.rename_target = None;
                    }
                });
            });
    }

    // --- Open With Dialog ---
    if let Some(target) = app.explorer.show_open_with_for.clone() {
        if app.explorer.open_with_apps.is_empty() && app.explorer.open_with_rx.is_none() {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(discover_open_with_apps());
            });
            app.explorer.open_with_rx = Some(rx);
        }
        let loading_apps = app.explorer.open_with_rx.is_some();
        let apps = app.explorer.open_with_apps.clone();
        egui::Window::new("Open With…")
            .collapsible(false)
            .resizable(true)
            .default_size(egui::vec2(340.0, 380.0))
            .show(ui.ctx(), |ui| {
                ui.label(
                    RichText::new(target.file_name().unwrap_or_default().to_string_lossy())
                        .strong(),
                );
                if loading_apps {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Discovering installed apps…");
                    });
                }
                egui::ScrollArea::vertical()
                    .max_height(280.0)
                    .show(ui, |ui| {
                        for a in &apps {
                            if ui.selectable_label(false, &a.name).clicked() {
                                if let Err(e) =
                                    open_with_app(&target, &a.app_path.to_string_lossy())
                                {
                                    app.push_toast(e.to_string(), true);
                                }
                                app.explorer.show_open_with_for = None;
                            }
                        }
                    });
                if secondary_button(ui, p, None, "Close").clicked() {
                    app.explorer.show_open_with_for = None;
                }
            });
    }
}

fn render_pane_list(
    app: &mut DevPanelApp,
    ui: &mut Ui,
    p: &Palette,
    entries: &[DirEntryInfo],
    _project_root: Option<&Path>,
    _secondary: bool,
) {
    if entries.is_empty() {
        empty_state(
            ui,
            p,
            Icon::Folder,
            "Empty folder",
            "No files match the current filter in this directory.",
            p.text_muted,
            |_| {},
        );
        return;
    }

    let mode = app.explorer.tabs[app.explorer.active_tab].view_mode;
    card(p).show(ui, |ui| match mode {
        ViewMode::Grid => {
            ui.horizontal_wrapped(|ui| {
                for entry in entries {
                    let selected = app.explorer.tabs[app.explorer.active_tab]
                        .selected
                        .contains(&entry.path);
                    let resp = subtle_panel(p)
                        .show(ui, |ui| {
                            ui.set_width(136.0);
                            ui.vertical_centered(|ui| {
                                draw_icon(
                                    ui,
                                    if entry.is_dir {
                                        Icon::Folder
                                    } else {
                                        Icon::File
                                    },
                                    24.0,
                                    if selected {
                                        p.accent
                                    } else if entry.is_dir {
                                        p.info
                                    } else {
                                        p.text_secondary
                                    },
                                );
                                ui.add(
                                    egui::Label::new(RichText::new(&entry.name).size(TEXT_META))
                                        .truncate(),
                                );
                            });
                        })
                        .response
                        .interact(egui::Sense::click());
                    if resp.clicked() {
                        toggle_select(app, &entry.path);
                        app.explorer.inspector_entry = Some(entry.clone());
                    }
                    if resp.double_clicked() {
                        open_or_enter(app, entry);
                    }
                }
            });
        }
        ViewMode::List => {
            let show_date = ui.available_width() >= 540.0;
            let show_mode = ui.available_width() >= 420.0;
            let list_h = (ui.available_height() - 40.0).clamp(220.0, 540.0);
            egui::ScrollArea::vertical()
                .id_salt("explorer_list_scroll")
                .max_height(list_h)
                .show(ui, |ui| {
                    for entry in entries {
                        let selected = app
                            .explorer
                            .tabs
                            .get(app.explorer.active_tab)
                            .is_some_and(|t| t.selected.contains(&entry.path));
                        let row_resp = ui
                            .horizontal(|ui| {
                                let mut chk = selected;
                                if ui.checkbox(&mut chk, "").changed() {
                                    toggle_select(app, &entry.path);
                                }
                                draw_icon(
                                    ui,
                                    if entry.is_dir {
                                        Icon::Folder
                                    } else {
                                        Icon::File
                                    },
                                    14.0,
                                    if entry.is_dir { p.info } else { p.text_muted },
                                );
                                let reserve = 76.0
                                    + if show_mode { 76.0 } else { 0.0 }
                                    + if show_date { 118.0 } else { 0.0 };
                                let max_name_w = (ui.available_width() - reserve).max(90.0);
                                let name_resp = ui
                                    .allocate_ui_with_layout(
                                        egui::vec2(max_name_w, 0.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            ui.add(
                                                egui::Button::selectable(selected, &entry.name)
                                                    .truncate(),
                                            )
                                            .on_hover_text(&entry.name)
                                        },
                                    )
                                    .inner;
                                if entry.is_symlink && show_mode {
                                    status_badge(ui, Icon::ExternalLink, "symlink", p.warn);
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let sz_text = if entry.is_dir {
                                        app.explorer
                                            .folder_sizes
                                            .get(&entry.path)
                                            .map(|(b, _)| format_bytes(*b))
                                            .unwrap_or_else(|| "—".into())
                                    } else {
                                        format_bytes(entry.size_bytes)
                                    };
                                    ui.label(
                                        RichText::new(sz_text)
                                            .monospace()
                                            .size(TEXT_CAPTION)
                                            .color(p.text_muted),
                                    );
                                    if show_mode {
                                        ui.label(
                                            RichText::new(&entry.mode_rwx)
                                                .monospace()
                                                .size(TEXT_CAPTION)
                                                .color(p.text_muted),
                                        );
                                    }
                                    if show_date && let Some(m) = entry.modified {
                                        ui.label(
                                            RichText::new(m.format("%Y-%m-%d %H:%M").to_string())
                                                .size(TEXT_CAPTION)
                                                .color(p.text_muted),
                                        );
                                    }
                                });
                                name_resp
                            })
                            .inner;
                        if row_resp.clicked() {
                            app.explorer.inspector_entry = Some(entry.clone());
                        }
                        if row_resp.double_clicked() {
                            open_or_enter(app, entry);
                        }
                        row_resp.context_menu(|ui| {
                            if ui.button("Open").clicked() {
                                open_or_enter(app, entry);
                                ui.close();
                            }
                            if ui.button("Open With…").clicked() {
                                app.explorer.show_open_with_for = Some(entry.path.clone());
                                ui.close();
                            }
                            if ui.button("Quick Look").clicked() {
                                if let Err(e) = open_quick_look(&entry.path) {
                                    app.push_toast(e.to_string(), true);
                                }
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Reveal in Finder").clicked() {
                                if let Err(e) = reveal_in_finder(&entry.path) {
                                    app.push_toast(e.to_string(), true);
                                }
                                ui.close();
                            }
                            if ui.button("Open in Terminal").clicked() {
                                if let Err(e) = open_in_terminal(&entry.path) {
                                    app.push_toast(e.to_string(), true);
                                }
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Copy Absolute Path").clicked() {
                                let s = format_path(
                                    &entry.path,
                                    PathCopyFormat::AbsoluteFile,
                                    _project_root,
                                );
                                app.copy_with_feedback(
                                    ui.ctx(),
                                    "exp_ctx_abs",
                                    s,
                                    "Copied absolute path.",
                                );
                                ui.close();
                            }
                            if ui.button("Copy Filename").clicked() {
                                let s = format_path(
                                    &entry.path,
                                    PathCopyFormat::FileName,
                                    _project_root,
                                );
                                app.copy_with_feedback(
                                    ui.ctx(),
                                    "exp_ctx_name",
                                    s,
                                    "Copied filename.",
                                );
                                ui.close();
                            }
                            if ui.button("Copy Relative Path").clicked() {
                                let s = format_path(
                                    &entry.path,
                                    PathCopyFormat::RelativeToProject,
                                    _project_root,
                                );
                                app.copy_with_feedback(
                                    ui.ctx(),
                                    "exp_ctx_rel",
                                    s,
                                    "Copied relative path.",
                                );
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Rename…").clicked() {
                                app.explorer.rename_target = Some(entry.path.clone());
                                app.explorer.rename_input = entry.name.clone();
                                ui.close();
                            }
                            if ui.button("Duplicate").clicked() {
                                match duplicate_item(&entry.path) {
                                    Ok(_) => app.explorer.dirty = true,
                                    Err(e) => app.push_toast(e.to_string(), true),
                                }
                                ui.close();
                            }
                            if ui.button("Move to Trash…").clicked() {
                                app.explorer.confirm_trash = Some(vec![entry.path.clone()]);
                                ui.close();
                            }
                        });
                    }
                });
        }
    });
}

fn render_secondary_pane(
    app: &mut DevPanelApp,
    ui: &mut Ui,
    p: &Palette,
    entries: &[DirEntryInfo],
) {
    card(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Pane 2").strong().size(TEXT_META));
            if icon_button(ui, p, Icon::ArrowUp, "Go to parent folder", None).clicked()
                && app.explorer.secondary_tab.go_parent()
            {
                app.explorer.secondary_path_input = app
                    .explorer
                    .secondary_tab
                    .current_dir
                    .to_string_lossy()
                    .into_owned();
                app.explorer.dirty = true;
            }
            let r = ui.add(
                egui::TextEdit::singleline(&mut app.explorer.secondary_path_input)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(ui.available_width()),
            );
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let d = PathBuf::from(app.explorer.secondary_path_input.trim());
                if d.is_dir() {
                    app.explorer.secondary_tab.navigate(d);
                    app.explorer.dirty = true;
                }
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("exp_sec_scroll")
            .max_height(350.0)
            .show(ui, |ui| {
                for entry in entries {
                    let resp = ui
                        .horizontal(|ui| {
                            draw_icon(
                                ui,
                                if entry.is_dir {
                                    Icon::Folder
                                } else {
                                    Icon::File
                                },
                                13.0,
                                if entry.is_dir { p.info } else { p.text_muted },
                            );
                            ui.selectable_label(false, &entry.name)
                        })
                        .inner;
                    if resp.double_clicked() && entry.is_dir {
                        app.explorer.secondary_tab.navigate(entry.path.clone());
                        app.explorer.secondary_path_input =
                            entry.path.to_string_lossy().into_owned();
                        app.explorer.dirty = true;
                    }
                }
            });
    });
}

fn render_inspector(
    app: &mut DevPanelApp,
    ui: &mut Ui,
    p: &Palette,
    info: &DirEntryInfo,
    project_root: Option<&Path>,
) {
    card(p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&info.name).size(TEXT_SECTION).strong());
            status_badge(ui, Icon::Info, &info.mime_type, p.info);
            status_badge(
                ui,
                Icon::Shield,
                &format!("{} ({})", info.mode_rwx, info.mode_octal),
                p.text_muted,
            );
            if info.is_symlink
                && let Some(ref t) = info.symlink_target
            {
                status_badge(
                    ui,
                    Icon::ExternalLink,
                    &format!("→ {}", t.display()),
                    p.warn,
                );
            }
        });
        ui.label(
            RichText::new(info.path.display().to_string())
                .monospace()
                .size(TEXT_MONO)
                .color(p.text_secondary),
        );
        ui.add_space(SPACE_XS);
        ui.horizontal_wrapped(|ui| {
            if primary_button(ui, p, Some(Icon::ExternalLink), "Open").clicked() {
                open_or_enter(app, info);
            }
            if secondary_button(ui, p, Some(Icon::Sparkle), "Open With…").clicked() {
                app.explorer.show_open_with_for = Some(info.path.clone());
            }
            if secondary_button(ui, p, Some(Icon::Search), "Quick Look").clicked()
                && let Err(e) = open_quick_look(&info.path)
            {
                app.push_toast(e.to_string(), true);
            }
            if secondary_button(ui, p, Some(Icon::Folder), "Reveal in Finder").clicked()
                && let Err(e) = reveal_in_finder(&info.path)
            {
                app.push_toast(e.to_string(), true);
            }
            if secondary_button(ui, p, Some(Icon::Terminal), "Open in Terminal").clicked()
                && let Err(e) = open_in_terminal(&info.path)
            {
                app.push_toast(e.to_string(), true);
            }
            if info.is_dir && secondary_button(ui, p, Some(Icon::Cpu), "Calc Size").clicked() {
                app.explorer.start_folder_size(info.path.clone());
            }
            if secondary_button(ui, p, Some(Icon::Edit), "Rename").clicked() {
                app.explorer.rename_target = Some(info.path.clone());
                app.explorer.rename_input = info.name.clone();
            }
            if secondary_button(ui, p, Some(Icon::Copy), "Duplicate").clicked() {
                match duplicate_item(&info.path) {
                    Ok(_) => app.explorer.dirty = true,
                    Err(e) => app.push_toast(e.to_string(), true),
                }
            }
            if danger_button(ui, p, Some(Icon::Trash), "Trash").clicked() {
                app.explorer.confirm_trash = Some(vec![info.path.clone()]);
            }
        });
        ui.add_space(SPACE_XS);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Copy path:")
                    .size(TEXT_CAPTION)
                    .color(p.text_muted),
            );
            for (lbl, fmt) in [
                ("Abs File", PathCopyFormat::AbsoluteFile),
                ("Abs Dir", PathCopyFormat::AbsoluteDirectory),
                ("Name", PathCopyFormat::FileName),
                ("Parent", PathCopyFormat::ParentDirectory),
                ("Relative", PathCopyFormat::RelativeToProject),
            ] {
                if ui.small_button(lbl).clicked() {
                    let s = format_path(&info.path, fmt, project_root);
                    app.copy_with_feedback(ui.ctx(), "exp_copy_p", s, "Copied path to clipboard.");
                }
            }
            let ides: Vec<_> = app.explorer.ides.iter().take(4).cloned().collect();
            for ide in &ides {
                if ui.small_button(format!("Open in {}", ide.name)).clicked()
                    && let Err(e) = open_with_app(&info.path, &ide.app_path.to_string_lossy())
                {
                    app.push_toast(e.to_string(), true);
                }
            }
        });
    });
}

fn toggle_select(app: &mut DevPanelApp, path: &Path) {
    let set = &mut app.explorer.tabs[app.explorer.active_tab].selected;
    if set.contains(path) {
        set.remove(path);
    } else {
        set.insert(path.to_owned());
    }
}

fn open_or_enter(app: &mut DevPanelApp, entry: &DirEntryInfo) {
    if entry.is_dir {
        app.explorer.navigate_to(entry.path.clone());
        record_recent_dir(app, entry.path.clone());
    } else if let Err(e) = open_with_default(&entry.path) {
        app.push_toast(e.to_string(), true);
    }
}

fn toggle_favorite_dir(app: &mut DevPanelApp, dir: PathBuf) {
    if let Some(ref snap) = app.snap {
        let mut cfg = snap.config.clone();
        if let Some(pos) = cfg.favorite_dirs.iter().position(|d| d == &dir) {
            cfg.favorite_dirs.remove(pos);
        } else {
            cfg.favorite_dirs.push(dir);
        }
        let _ = app
            .engine
            .send(EngineCommand::UpdateAppConfig { config: cfg });
    }
}

fn record_recent_dir(app: &mut DevPanelApp, dir: PathBuf) {
    if let Some(ref snap) = app.snap {
        let mut cfg = snap.config.clone();
        cfg.recent_dirs.retain(|d| d != &dir);
        cfg.recent_dirs.insert(0, dir);
        cfg.recent_dirs.truncate(12);
        let _ = app
            .engine
            .send(EngineCommand::UpdateAppConfig { config: cfg });
    }
}
