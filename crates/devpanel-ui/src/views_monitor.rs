//! Process Manager (Activity Monitor-style), Development Environment Manager,
//! and Storage Analyzer (cancellable scan + live treemap + dev cache cleanup).

use crate::app::DevPanelApp;
use crate::design_system::{
    Icon, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_META, TEXT_MONO, card, danger_button,
    draw_icon, empty_state, icon_button, primary_button, search_field, secondary_button,
    section_header, segmented_tabs, status_badge, subtle_panel,
};
use crate::theme::{Palette, format_bytes};
use devpanel_core::env_manager::{
    DevEnvAudit, UserEnvOverrides, audit_dev_environment, compare_env_maps,
    write_shell_block_with_backup,
};
use devpanel_core::macos_native::reveal_in_finder;
use devpanel_core::processes::{
    ProcessEntry, ProcessSortField, list_processes, terminate_process_verified,
};
use devpanel_core::shell_env::LoginShellEnv;
use devpanel_core::storage::{StorageReport, scan_storage, trash_cleanup_paths};
use egui::{
    Align, Color32, CornerRadius, Layout, Rect, RichText, Stroke, StrokeKind, Ui, pos2, vec2,
};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use sysinfo::System;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvTab {
    Tools,
    PathAndConflicts,
    Variables,
    Compare,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageTab {
    Overview,
    DevCaches,
    LargeFiles,
    Duplicates,
    EmptyDirs,
}

pub struct MonitorState {
    pub sys: System,
    pub processes: Vec<ProcessEntry>,
    pub proc_loaded: bool,
    pub proc_search: String,
    pub proc_only_mine: bool,
    pub proc_sort: ProcessSortField,
    pub proc_desc: bool,
    pub confirm_kill: Option<(ProcessEntry, bool)>,

    pub env_tab: EnvTab,
    pub env_audit: Option<DevEnvAudit>,
    pub env_rx: Option<Receiver<DevEnvAudit>>,
    pub env_overrides: UserEnvOverrides,
    pub env_loaded: bool,
    pub new_env_key: String,
    pub new_env_val: String,
    pub show_shell_preview: bool,
    pub compare_left_idx: usize,
    pub compare_right_idx: usize,

    pub storage_root: String,
    pub storage_depth: usize,
    pub storage_tab: StorageTab,
    pub storage_report: Option<StorageReport>,
    pub storage_cancel: Option<Arc<AtomicBool>>,
    pub storage_rx: Option<Receiver<StorageReport>>,
    pub confirm_trash_cache: Option<Vec<PathBuf>>,
    pub cached_apfs_volume: Option<(u64, u64)>,
}

impl Default for MonitorState {
    fn default() -> Self {
        let home = directories::BaseDirs::new()
            .map(|b| b.home_dir().to_string_lossy().into_owned())
            .unwrap_or_else(|| "/".into());
        Self {
            sys: System::new(),
            processes: Vec::new(),
            proc_loaded: false,
            proc_search: String::new(),
            proc_only_mine: true,
            proc_sort: ProcessSortField::Cpu,
            proc_desc: true,
            confirm_kill: None,
            env_tab: EnvTab::Tools,
            env_audit: None,
            env_rx: None,
            env_overrides: UserEnvOverrides::default(),
            env_loaded: false,
            new_env_key: String::new(),
            new_env_val: String::new(),
            show_shell_preview: false,
            compare_left_idx: 0,
            compare_right_idx: 1,
            storage_root: home,
            storage_depth: 6,
            storage_tab: StorageTab::Overview,
            storage_report: None,
            storage_cancel: None,
            storage_rx: None,
            confirm_trash_cache: None,
            cached_apfs_volume: None,
        }
    }
}

impl MonitorState {
    pub fn refresh_processes(&mut self) {
        self.processes = list_processes(&mut self.sys);
        self.proc_loaded = true;
    }

    fn start_env_audit(&mut self) {
        if self.env_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let env = LoginShellEnv::capture(None);
            let _ = tx.send(audit_dev_environment(&env));
        });
        self.env_rx = Some(rx);
    }

    fn poll_env_audit(&mut self) {
        if let Some(ref rx) = self.env_rx
            && let Ok(audit) = rx.try_recv()
        {
            self.env_audit = Some(audit);
            self.env_rx = None;
        }
    }

    fn poll_storage(&mut self) {
        if let Some(ref rx) = self.storage_rx
            && let Ok(rep) = rx.try_recv()
        {
            self.storage_report = Some(rep);
            self.storage_rx = None;
            self.storage_cancel = None;
        }
    }

    fn start_storage_scan(&mut self) {
        if let Some(c) = self.storage_cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
        let root = PathBuf::from(self.storage_root.trim());
        let depth = self.storage_depth.clamp(2, 12);
        let cancel = Arc::new(AtomicBool::new(false));
        let c_clone = cancel.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let rep = scan_storage(&root, depth, &c_clone);
            let _ = tx.send(rep);
        });
        self.storage_cancel = Some(cancel);
        self.storage_rx = Some(rx);
    }
}

// =========================================================================
// PROCESS MANAGER
// =========================================================================

pub fn render_processes(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    if !app.monitor_state.proc_loaded {
        app.monitor_state.refresh_processes();
    }

    card(p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            search_field(
                ui,
                p,
                &mut app.monitor_state.proc_search,
                "Search process, PID, or path…",
                250.0,
            );
            ui.checkbox(&mut app.monitor_state.proc_only_mine, "My processes only");
            for (sf, lbl) in [
                (ProcessSortField::Cpu, "CPU"),
                (ProcessSortField::Memory, "Memory"),
                (ProcessSortField::Pid, "PID"),
                (ProcessSortField::Name, "Name"),
                (ProcessSortField::Uptime, "Uptime"),
            ] {
                let sel = app.monitor_state.proc_sort == sf;
                if ui.selectable_label(sel, lbl).clicked() {
                    if sel {
                        app.monitor_state.proc_desc = !app.monitor_state.proc_desc;
                    } else {
                        app.monitor_state.proc_sort = sf;
                        app.monitor_state.proc_desc = true;
                    }
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if secondary_button(ui, p, Some(Icon::Refresh), "Refresh").clicked() {
                    app.monitor_state.refresh_processes();
                }
                status_badge(
                    ui,
                    Icon::Cpu,
                    &format!("{} procs", app.monitor_state.processes.len()),
                    p.info,
                );
            });
        });
    });

    ui.add_space(SPACE_SM);

    let needle = app.monitor_state.proc_search.to_lowercase();
    let mut rows: Vec<ProcessEntry> = app
        .monitor_state
        .processes
        .iter()
        .filter(|pr| !app.monitor_state.proc_only_mine || pr.is_owned_by_current_user)
        .filter(|pr| {
            needle.is_empty()
                || pr.name.to_lowercase().contains(&needle)
                || pr.pid.to_string().contains(&needle)
                || pr
                    .exe_path
                    .as_deref()
                    .is_some_and(|e| e.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect();

    rows.sort_by(|a, b| {
        let ord = match app.monitor_state.proc_sort {
            ProcessSortField::Cpu => a
                .cpu_percent
                .partial_cmp(&b.cpu_percent)
                .unwrap_or(std::cmp::Ordering::Equal),
            ProcessSortField::Memory => a.memory_bytes.cmp(&b.memory_bytes),
            ProcessSortField::Pid => a.pid.cmp(&b.pid),
            ProcessSortField::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            ProcessSortField::Uptime => a.run_seconds.cmp(&b.run_seconds),
        };
        if app.monitor_state.proc_desc {
            ord.reverse()
        } else {
            ord
        }
    });
    rows.truncate(120);

    card(p).show(ui, |ui| {
        let compact_proc = ui.available_width() < 640.0;
        let max_h = (ui.available_height() - 40.0).clamp(220.0, 560.0);
        egui::ScrollArea::both()
            .id_salt("proc_table_scroll")
            .max_height(max_h)
            .show(ui, |ui| {
                egui::Grid::new("proc_table_grid")
                    .striped(true)
                    .num_columns(if compact_proc { 5 } else { 7 })
                    .spacing([14.0, 6.0])
                    .show(ui, |ui| {
                        let hdrs: &[&str] = if compact_proc {
                            &["PID", "Name", "CPU", "Memory", "Action"]
                        } else {
                            &["PID", "PPID", "Name", "Owner", "CPU", "Memory", "Action"]
                        };
                        for hdr in hdrs {
                            ui.label(
                                RichText::new(*hdr)
                                    .strong()
                                    .size(TEXT_CAPTION)
                                    .color(p.text_muted),
                            );
                        }
                        ui.end_row();
                        for pr in rows {
                            ui.label(
                                RichText::new(pr.pid.to_string())
                                    .monospace()
                                    .size(TEXT_META),
                            );
                            if !compact_proc {
                                ui.label(
                                    RichText::new(
                                        pr.ppid
                                            .map(|v| v.to_string())
                                            .unwrap_or_else(|| "—".into()),
                                    )
                                    .monospace()
                                    .size(TEXT_CAPTION)
                                    .color(p.text_muted),
                                );
                            }
                            ui.add(
                                egui::Label::new(RichText::new(&pr.name).size(TEXT_BODY).strong())
                                    .truncate(),
                            )
                            .on_hover_text(pr.exe_path.as_deref().unwrap_or("No path info"));
                            if !compact_proc {
                                ui.label(
                                    RichText::new(&pr.owner)
                                        .size(TEXT_CAPTION)
                                        .color(p.text_muted),
                                );
                            }
                            ui.label(
                                RichText::new(format!("{:.1}%", pr.cpu_percent))
                                    .monospace()
                                    .size(TEXT_META),
                            );
                            ui.label(
                                RichText::new(format_bytes(pr.memory_bytes))
                                    .monospace()
                                    .size(TEXT_META),
                            );
                            if !pr.is_protected_system && pr.identity.is_some() {
                                ui.horizontal(|ui| {
                                    if crate::design_system::compact_button(ui, "Stop").clicked() {
                                        app.monitor_state.confirm_kill = Some((pr.clone(), false));
                                    }
                                    if danger_button(ui, p, None, "Force").clicked() {
                                        app.monitor_state.confirm_kill = Some((pr.clone(), true));
                                    }
                                });
                            } else {
                                ui.label(
                                    RichText::new("Protected")
                                        .size(TEXT_CAPTION)
                                        .color(p.text_muted),
                                );
                            }
                            ui.end_row();
                        }
                    });
            });
    });

    if let Some((target, force)) = app.monitor_state.confirm_kill.clone() {
        egui::Window::new(if force {
            "Confirm Force Quit (SIGKILL)"
        } else {
            "Confirm Graceful Stop (SIGTERM)"
        })
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ui.ctx(), |ui| {
            ui.label(
                RichText::new(format!(
                    "Send {} to '{}' (PID {})?",
                    if force { "SIGKILL" } else { "SIGTERM" },
                    target.name,
                    target.pid
                ))
                .strong(),
            );
            ui.label(
                RichText::new("DevPanel verifies current-user ownership and process start-time before signaling.")
                    .size(TEXT_META)
                    .color(p.text_muted),
            );
            ui.horizontal(|ui| {
                if danger_button(
                    ui,
                    p,
                    Some(Icon::Stop),
                    if force { "Force Kill" } else { "Send SIGTERM" },
                )
                .clicked()
                {
                    if let Some(ident) = target.identity {
                        match terminate_process_verified(ident, force, true) {
                            Ok(()) => {
                                app.push_toast(format!("Signaled PID {}.", target.pid), false);
                                app.monitor_state.refresh_processes();
                            }
                            Err(e) => app.push_toast(e.to_string(), true),
                        }
                    }
                    app.monitor_state.confirm_kill = None;
                }
                if secondary_button(ui, p, None, "Cancel").clicked() {
                    app.monitor_state.confirm_kill = None;
                }
            });
        });
    }
}

// =========================================================================
// DEVELOPMENT ENVIRONMENT MANAGER
// =========================================================================

pub fn render_environment(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    app.monitor_state.poll_env_audit();
    if !app.monitor_state.env_loaded {
        app.monitor_state.start_env_audit();
        if let Some(ref snap) = app.snap {
            app.monitor_state.env_overrides =
                UserEnvOverrides::load(&snap.paths.env_overrides_file);
        }
        app.monitor_state.env_loaded = true;
    }

    ui.horizontal_wrapped(|ui| {
        segmented_tabs(
            ui,
            p,
            &mut app.monitor_state.env_tab,
            &[
                (EnvTab::Tools, Icon::Terminal, "Toolchains"),
                (EnvTab::PathAndConflicts, Icon::Alert, "PATH & Conflicts"),
                (EnvTab::Variables, Icon::Settings, "Env Editor"),
                (EnvTab::Compare, Icon::Layers, "Compare Projects"),
            ],
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if app.monitor_state.env_rx.is_some() {
                ui.spinner();
                ui.label(
                    RichText::new("Auditing…")
                        .size(TEXT_META)
                        .color(p.text_muted),
                );
            } else if secondary_button(ui, p, Some(Icon::Refresh), "Re-audit").clicked() {
                app.monitor_state.start_env_audit();
            }
        });
    });

    ui.add_space(SPACE_SM);

    let Some(audit) = app.monitor_state.env_audit.clone() else {
        card(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    "Capturing login shell and auditing Java, Node.js, PHP, Rust, Git, and Docker…",
                );
            });
        });
        return;
    };

    match app.monitor_state.env_tab {
        EnvTab::Tools => {
            card(p).show(ui, |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt("env_tools_scroll")
                    .show(ui, |ui| {
                        egui::Grid::new("dev_env_tools_grid")
                            .striped(true)
                            .num_columns(5)
                            .spacing([14.0, 6.0])
                            .show(ui, |ui| {
                                for h in ["Stack", "Tool", "Status", "Version", "Location"] {
                                    ui.label(
                                        RichText::new(h)
                                            .strong()
                                            .size(TEXT_CAPTION)
                                            .color(p.text_muted),
                                    );
                                }
                                ui.end_row();
                                for t in &audit.tools {
                                    ui.label(RichText::new(&t.ecosystem).size(TEXT_META));
                                    ui.label(RichText::new(&t.tool).monospace().strong());
                                    if !t.available {
                                        status_badge(ui, Icon::Ring, "Missing", p.text_muted);
                                    } else if t.has_conflict {
                                        status_badge(ui, Icon::Alert, "Conflict", p.warn);
                                    } else {
                                        status_badge(ui, Icon::Check, "Ready", p.ok);
                                    }
                                    ui.label(
                                        RichText::new(t.version.as_deref().unwrap_or("—"))
                                            .size(TEXT_CAPTION)
                                            .color(p.text_secondary),
                                    );
                                    if let Some(ref exe) = t.executable {
                                        let exe_str = exe.display().to_string();
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&exe_str)
                                                        .monospace()
                                                        .size(TEXT_CAPTION),
                                                )
                                                .truncate(),
                                            )
                                            .on_hover_text(&exe_str);
                                            if crate::design_system::compact_button(ui, "Reveal")
                                                .clicked()
                                                && let Some(par) = exe.parent()
                                                && let Err(e) = reveal_in_finder(par)
                                            {
                                                app.push_toast(format!("Reveal failed: {e}"), true);
                                            }
                                        });
                                    } else {
                                        ui.label("—");
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            });
            if !audit.rust_toolchains.is_empty() {
                ui.add_space(SPACE_SM);
                card(p).show(ui, |ui| {
                    section_header(ui, p, "Installed Rust Toolchains", None);
                    for tc in &audit.rust_toolchains {
                        ui.label(RichText::new(tc).monospace().size(TEXT_MONO));
                    }
                });
            }
        }
        EnvTab::PathAndConflicts => {
            if !audit.conflicts.is_empty() {
                card(p).show(ui, |ui| {
                    section_header(ui, p, "Conflicting Installations Detected", None);
                    for c in &audit.conflicts {
                        ui.label(
                            RichText::new(format!("• {c}"))
                                .size(TEXT_META)
                                .color(p.warn),
                        );
                    }
                });
                ui.add_space(SPACE_SM);
            }
            card(p).show(ui, |ui| {
                section_header(
                    ui,
                    p,
                    &format!("PATH Entries ({})", audit.path_entries.len()),
                    Some("Order determines which version wins when tools overlap."),
                );
                for entry in &audit.path_entries {
                    let is_dup = audit.duplicate_path_entries.contains(entry);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(entry).monospace().size(TEXT_MONO));
                        if is_dup {
                            status_badge(ui, Icon::Alert, "Duplicate", p.warn);
                        }
                    });
                }
            });
        }
        EnvTab::Variables => {
            card(p).show(ui, |ui| {
                section_header(
                    ui,
                    p,
                    "DevPanel User Environment Overrides (0600)",
                    Some("Saved separately from your shell dotfiles. Preview & backup before exporting to ~/.zshrc."),
                );
                ui.add_space(SPACE_SM);
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut app.monitor_state.new_env_key)
                            .hint_text("KEY (e.g. JAVA_HOME)")
                            .desired_width(180.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut app.monitor_state.new_env_val)
                            .hint_text("Value")
                            .desired_width(260.0),
                    );
                    if primary_button(ui, p, Some(Icon::Plus), "Set Variable").clicked() {
                        let k = app.monitor_state.new_env_key.trim().to_string();
                        let v = app.monitor_state.new_env_val.trim().to_string();
                        if devpanel_core::env_manager::validate_env_key(&k).is_ok() {
                            app.monitor_state.env_overrides.vars.insert(k, v);
                            app.monitor_state.new_env_key.clear();
                            app.monitor_state.new_env_val.clear();
                            save_env_overrides(app);
                        } else {
                            app.push_toast("Invalid env variable name (use A-Z, 0-9, _).", true);
                        }
                    }
                });
                ui.add_space(SPACE_SM);
                let keys: Vec<String> = app
                    .monitor_state
                    .env_overrides
                    .vars
                    .keys()
                    .cloned()
                    .collect();
                for k in keys {
                    if let Some(v) = app.monitor_state.env_overrides.vars.get(&k).cloned() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&k).monospace().strong());
                            ui.label(RichText::new(v).monospace().color(p.text_secondary));
                            if icon_button(ui, p, Icon::Trash, "Remove variable", Some(p.err))
                                .clicked()
                            {
                                app.monitor_state.env_overrides.vars.remove(&k);
                                save_env_overrides(app);
                            }
                        });
                    }
                }
                ui.add_space(SPACE_SM);
                ui.horizontal(|ui| {
                    if secondary_button(ui, p, Some(Icon::Search), "Preview ~/.zshrc Export")
                        .clicked()
                    {
                        app.monitor_state.show_shell_preview = !app.monitor_state.show_shell_preview;
                    }
                });
                if app.monitor_state.show_shell_preview {
                    subtle_panel(p).show(ui, |ui| {
                        let preview_txt = app
                            .monitor_state
                            .env_overrides
                            .preview_shell_block()
                            .unwrap_or_else(|e| format!("Invalid override: {e}"));
                        ui.label(
                            RichText::new(preview_txt)
                                .monospace()
                                .size(TEXT_MONO),
                        );
                        ui.add_space(SPACE_XS);
                        if primary_button(
                            ui,
                            p,
                            Some(Icon::Check),
                            "Backup ~/.zshrc & Apply Block",
                        )
                        .clicked()
                            && let (Some(base), Some(snap)) =
                                (directories::BaseDirs::new(), app.snap.as_ref())
                        {
                            let zshrc = base.home_dir().join(".zshrc");
                            match write_shell_block_with_backup(
                                &zshrc,
                                &snap.paths.backups_dir,
                                &app.monitor_state.env_overrides,
                                true,
                            ) {
                                Ok(bak) => app.push_toast(
                                    format!("Updated ~/.zshrc (backup: {})", bak.display()),
                                    false,
                                ),
                                Err(e) => app.push_toast(e.to_string(), true),
                            }
                        }
                    });
                }
            });
        }
        EnvTab::Compare => {
            card(p).show(ui, |ui| {
                section_header(
                    ui,
                    p,
                    "Compare Project Service Environments",
                    Some("Secret values are automatically masked."),
                );
                if let Some(ref snap) = app.snap
                    && snap.projects.len() >= 2
                {
                    let len = snap.projects.len();
                    app.monitor_state.compare_left_idx =
                        app.monitor_state.compare_left_idx.min(len - 1);
                    app.monitor_state.compare_right_idx =
                        app.monitor_state.compare_right_idx.min(len - 1);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Left:").size(TEXT_META).color(p.text_muted));
                        egui::ComboBox::from_id_salt("cmp_left_proj")
                            .selected_text(&snap.projects[app.monitor_state.compare_left_idx].name)
                            .show_ui(ui, |ui| {
                                for (i, pr) in snap.projects.iter().enumerate() {
                                    ui.selectable_value(
                                        &mut app.monitor_state.compare_left_idx,
                                        i,
                                        &pr.name,
                                    );
                                }
                            });
                        ui.label(RichText::new("Right:").size(TEXT_META).color(p.text_muted));
                        egui::ComboBox::from_id_salt("cmp_right_proj")
                            .selected_text(&snap.projects[app.monitor_state.compare_right_idx].name)
                            .show_ui(ui, |ui| {
                                for (i, pr) in snap.projects.iter().enumerate() {
                                    ui.selectable_value(
                                        &mut app.monitor_state.compare_right_idx,
                                        i,
                                        &pr.name,
                                    );
                                }
                            });
                    });
                    ui.add_space(SPACE_XS);
                    let collect_env = |pr: &devpanel_core::models::Project| {
                        let mut m = BTreeMap::new();
                        for s in &pr.services {
                            for (k, v) in &s.env {
                                m.insert(k.clone(), v.clone());
                            }
                        }
                        m
                    };
                    let pl = &snap.projects[app.monitor_state.compare_left_idx];
                    let pr = &snap.projects[app.monitor_state.compare_right_idx];
                    let rows = compare_env_maps(&collect_env(pl), &collect_env(pr));
                    if rows.is_empty() {
                        ui.label(
                            "No explicit inline env overrides found in the selected projects.",
                        );
                    } else {
                        egui::ScrollArea::both()
                            .id_salt("env_cmp_scroll")
                            .max_height(360.0)
                            .show(ui, |ui| {
                                egui::Grid::new("env_cmp_grid")
                                    .striped(true)
                                    .num_columns(4)
                                    .spacing([14.0, 6.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("Key").strong().size(TEXT_CAPTION));
                                        ui.label(
                                            RichText::new(&pl.name).strong().size(TEXT_CAPTION),
                                        );
                                        ui.label(
                                            RichText::new(&pr.name).strong().size(TEXT_CAPTION),
                                        );
                                        ui.label(
                                            RichText::new("Status").strong().size(TEXT_CAPTION),
                                        );
                                        ui.end_row();
                                        for r in rows {
                                            ui.label(RichText::new(&r.key).monospace());
                                            ui.label(RichText::new(&r.left_display).monospace());
                                            ui.label(
                                                RichText::new(&r.right_display).monospace().color(
                                                    if r.differs {
                                                        p.warn
                                                    } else {
                                                        p.text_secondary
                                                    },
                                                ),
                                            );
                                            if r.differs {
                                                status_badge(ui, Icon::Alert, "Differs", p.warn);
                                            } else {
                                                status_badge(ui, Icon::Check, "Same", p.ok);
                                            }
                                            ui.end_row();
                                        }
                                    });
                            });
                    }
                } else {
                    ui.label(
                        RichText::new(
                            "Add at least two projects to compare their environment keys.",
                        )
                        .color(p.text_muted),
                    );
                }
            });
        }
    }
}

fn save_env_overrides(app: &mut DevPanelApp) {
    let err = app.snap.as_ref().and_then(|snap| {
        app.monitor_state
            .env_overrides
            .save(&snap.paths.env_overrides_file)
            .err()
            .map(|e| e.to_string())
    });
    if let Some(e) = err {
        app.push_toast(format!("Failed to save environment overrides: {e}"), true);
    }
}

// =========================================================================
// STORAGE ANALYZER (w/ Treemap & Safe Trash Cleanup)
// =========================================================================

pub fn render_storage(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    app.monitor_state.poll_storage();
    let scanning = app.monitor_state.storage_rx.is_some();

    // Cache APFS root volume free/total space once (avoid per-frame Disks syscalls).
    let (apfs_avail, apfs_total) = *app.monitor_state.cached_apfs_volume.get_or_insert_with(|| {
        let disks = sysinfo::Disks::new_with_refreshed_list();
        disks
            .iter()
            .find(|d| d.mount_point() == std::path::Path::new("/"))
            .or_else(|| disks.first())
            .map(|d| (d.available_space(), d.total_space()))
            .unwrap_or((0, 0))
    });

    if apfs_total > 0 {
        let used = apfs_total.saturating_sub(apfs_avail);
        subtle_panel(p).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                draw_icon(ui, Icon::HardDrive, 14.0, p.info);
                ui.label(
                    RichText::new(format!(
                        "APFS Disk: {} free of {} ({} used)",
                        format_bytes(apfs_avail),
                        format_bytes(apfs_total),
                        format_bytes(used)
                    ))
                    .strong()
                    .size(TEXT_META),
                );
                ui.label(
                    RichText::new(
                        "· Note: macOS Finder includes purgeable APFS snapshots & caches in 'Available' space; DevPanel shows raw immediate free space.",
                    )
                    .size(TEXT_CAPTION)
                    .color(p.text_muted),
                );
            });
        });
        ui.add_space(SPACE_XS);
    }

    card(p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Folder:").size(TEXT_META).color(p.text_muted));
            let sw = (ui.available_width() - 280.0).clamp(140.0, 420.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.monitor_state.storage_root)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(sw),
            );
            if secondary_button(ui, p, Some(Icon::Folder), "Browse…").clicked()
                && let Some(dir) = rfd::FileDialog::new().pick_folder()
            {
                app.monitor_state.storage_root = dir.to_string_lossy().into_owned();
            }
            ui.label("Depth:");
            ui.add(egui::DragValue::new(&mut app.monitor_state.storage_depth).range(2..=12));
            if scanning {
                ui.spinner();
                if danger_button(ui, p, Some(Icon::Stop), "Cancel").clicked()
                    && let Some(ref c) = app.monitor_state.storage_cancel
                {
                    c.store(true, Ordering::Relaxed);
                }
            } else if primary_button(ui, p, Some(Icon::Search), "Scan Storage").clicked() {
                app.monitor_state.start_storage_scan();
            }
        });
    });

    ui.add_space(SPACE_SM);

    let Some(rep) = app.monitor_state.storage_report.clone() else {
        empty_state(
            ui,
            p,
            Icon::HardDrive,
            "Ready to analyze disk usage",
            "Choose a folder (such as your Developer directory or Home) to find large files, duplicates, and cleanable dev caches safely.",
            p.accent,
            |_| {},
        );
        return;
    };

    ui.horizontal_wrapped(|ui| {
        segmented_tabs(
            ui,
            p,
            &mut app.monitor_state.storage_tab,
            &[
                (StorageTab::Overview, Icon::HardDrive, "Treemap"),
                (StorageTab::DevCaches, Icon::Wrench, "Dev Caches"),
                (StorageTab::LargeFiles, Icon::File, "Large Files"),
                (StorageTab::Duplicates, Icon::Copy, "Duplicates"),
                (StorageTab::EmptyDirs, Icon::Folder, "Empty Dirs"),
            ],
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            status_badge(ui, Icon::Cpu, &format_bytes(rep.total_bytes), p.accent);
            if rep.skipped_inaccessible > 0 {
                status_badge(
                    ui,
                    Icon::Shield,
                    &format!("{} skipped (TCC)", rep.skipped_inaccessible),
                    p.warn,
                );
            }
        });
    });

    ui.add_space(SPACE_SM);

    match app.monitor_state.storage_tab {
        StorageTab::Overview => {
            card(p).show(ui, |ui| {
                section_header(
                    ui,
                    p,
                    "Visual Breakdown (Treemap)",
                    Some(&format!(
                        "{} files · {} folders{}",
                        rep.total_files,
                        rep.total_dirs,
                        if rep.cancelled { " (cancelled)" } else { "" }
                    )),
                );
                ui.add_space(SPACE_XS);
                let avail_w = ui.available_width().max(260.0);
                let map_h = (avail_w * 0.28).clamp(200.0, 380.0);
                let (canvas, _) =
                    ui.allocate_exact_size(vec2(avail_w, map_h), egui::Sense::hover());
                // High-contrast opaque fills guaranteeing >= 4.5:1 with white labels in Light & Dark Mode.
                let palette_cols = [
                    Color32::from_rgb(29, 78, 216),
                    Color32::from_rgb(4, 120, 87),
                    Color32::from_rgb(180, 83, 9),
                    Color32::from_rgb(109, 40, 217),
                    Color32::from_rgb(3, 105, 161),
                    Color32::from_rgb(190, 18, 60),
                ];
                for (i, tr) in rep.treemap.iter().enumerate() {
                    let r = Rect::from_min_size(
                        pos2(
                            canvas.left() + tr.rect[0] * avail_w,
                            canvas.top() + tr.rect[1] * map_h,
                        ),
                        vec2(
                            (tr.rect[2] * avail_w - 2.0).max(2.0),
                            (tr.rect[3] * map_h - 2.0).max(2.0),
                        ),
                    );
                    let col = palette_cols[i % palette_cols.len()];
                    ui.painter().rect_filled(r, CornerRadius::same(4), col);
                    ui.painter().rect_stroke(
                        r,
                        CornerRadius::same(4),
                        Stroke::new(1.0, p.bg_card),
                        StrokeKind::Inside,
                    );
                    let tile_resp = ui.interact(
                        r,
                        ui.id().with("treemap_tile").with(i),
                        egui::Sense::hover(),
                    );
                    let pct = if rep.total_bytes > 0 {
                        (tr.size_bytes as f64 / rep.total_bytes as f64) * 100.0
                    } else {
                        0.0
                    };
                    tile_resp.on_hover_text(format!(
                        "{}\n{} ({pct:.1}%)",
                        tr.label,
                        format_bytes(tr.size_bytes)
                    ));
                    if r.width() > 64.0 && r.height() > 28.0 {
                        ui.painter().with_clip_rect(r.shrink(4.0)).text(
                            pos2(r.left() + 6.0, r.top() + 7.0),
                            egui::Align2::LEFT_TOP,
                            format!("{}\n{}", tr.label, format_bytes(tr.size_bytes)),
                            egui::FontId::proportional(11.0),
                            Color32::WHITE,
                        );
                    }
                }
            });
            ui.add_space(SPACE_SM);
            card(p).show(ui, |ui| {
                section_header(ui, p, "Largest Directories", None);
                for d in rep.large_dirs.iter().take(12) {
                    ui.horizontal(|ui| {
                        draw_icon(ui, Icon::Folder, 13.0, p.info);
                        ui.label(
                            RichText::new(format_bytes(d.size_bytes))
                                .monospace()
                                .strong(),
                        );
                        ui.label(
                            RichText::new(d.path.display().to_string())
                                .monospace()
                                .size(TEXT_CAPTION),
                        );
                    });
                }
            });
        }
        StorageTab::DevCaches => {
            if rep.dev_caches.is_empty() {
                ui.label(
                    RichText::new("No developer caches found in this folder.").color(p.text_muted),
                );
            } else {
                for dc in &rep.dev_caches {
                    card(p).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            status_badge(ui, Icon::Wrench, &dc.category, p.warn);
                            ui.label(
                                RichText::new(format_bytes(dc.size_bytes))
                                    .monospace()
                                    .strong(),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(dc.path.display().to_string())
                                        .monospace()
                                        .size(TEXT_CAPTION),
                                )
                                .truncate(),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if danger_button(ui, p, Some(Icon::Trash), "Trash…").clicked() {
                                    app.monitor_state.confirm_trash_cache =
                                        Some(vec![dc.path.clone()]);
                                }
                                if crate::design_system::compact_button(ui, "Reveal").clicked()
                                    && let Err(e) = reveal_in_finder(&dc.path)
                                {
                                    app.push_toast(format!("Reveal failed: {e}"), true);
                                }
                            });
                        });
                    });
                    ui.add_space(SPACE_XS);
                }
            }
        }
        StorageTab::LargeFiles => {
            card(p).show(ui, |ui| {
                for f in &rep.large_files {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format_bytes(f.size_bytes))
                                .monospace()
                                .strong(),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(f.path.display().to_string())
                                    .monospace()
                                    .size(TEXT_CAPTION),
                            )
                            .truncate(),
                        )
                        .on_hover_text(f.path.display().to_string());
                        if crate::design_system::compact_button(ui, "Reveal").clicked()
                            && let Err(e) = reveal_in_finder(&f.path)
                        {
                            app.push_toast(format!("Reveal failed: {e}"), true);
                        }
                    });
                }
            });
        }
        StorageTab::Duplicates => {
            if rep.duplicates.is_empty() {
                ui.label(RichText::new("No duplicate files (≥ 4 KB) found.").color(p.ok));
            } else {
                for g in &rep.duplicates {
                    card(p).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            status_badge(
                                ui,
                                Icon::Copy,
                                &format!("{} copies", g.paths.len()),
                                p.warn,
                            );
                            ui.label(
                                RichText::new(format!(
                                    "Recoverable: {} (hash {})",
                                    format_bytes(g.recoverable_bytes),
                                    g.hash_prefix
                                ))
                                .size(TEXT_META),
                            );
                        });
                        for pt in &g.paths {
                            ui.label(
                                RichText::new(pt.display().to_string())
                                    .monospace()
                                    .size(TEXT_CAPTION),
                            );
                        }
                    });
                    ui.add_space(SPACE_XS);
                }
            }
        }
        StorageTab::EmptyDirs => {
            card(p).show(ui, |ui| {
                if rep.empty_dirs.is_empty() {
                    ui.label("No empty directories found.");
                } else {
                    for d in &rep.empty_dirs {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(d.display().to_string())
                                    .monospace()
                                    .size(TEXT_CAPTION),
                            );
                            if ui.small_button("Trash").clicked() {
                                app.monitor_state.confirm_trash_cache = Some(vec![d.clone()]);
                            }
                        });
                    }
                }
            });
        }
    }

    if let Some(paths) = app.monitor_state.confirm_trash_cache.clone() {
        let est_bytes: u64 = paths
            .iter()
            .map(|pt| {
                rep.dev_caches
                    .iter()
                    .find(|dc| &dc.path == pt)
                    .map(|dc| dc.size_bytes)
                    .or_else(|| {
                        rep.large_files
                            .iter()
                            .find(|lf| &lf.path == pt)
                            .map(|lf| lf.size_bytes)
                    })
                    .unwrap_or(0)
            })
            .sum();
        egui::Window::new("Confirm Trash Cleanup")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ui.ctx(), |ui| {
                let summary = if est_bytes > 0 {
                    format!(
                        "Dry-run: {} item(s) · ~{} estimated recoverable via macOS Trash",
                        paths.len(),
                        format_bytes(est_bytes)
                    )
                } else {
                    format!("Dry-run: {} item(s) will move to macOS Trash", paths.len())
                };
                ui.label(RichText::new(summary).strong());
                ui.label(
                    RichText::new("Items are moved to Trash (never rm -rf) so you can restore them from Finder.")
                        .size(TEXT_CAPTION)
                        .color(p.text_muted),
                );
                for pt in &paths {
                    ui.label(
                        RichText::new(pt.display().to_string())
                            .monospace()
                            .size(TEXT_CAPTION),
                    );
                }
                ui.horizontal(|ui| {
                    if danger_button(ui, p, Some(Icon::Trash), "Move to Trash").clicked() {
                        match trash_cleanup_paths(&paths, true) {
                            Ok(n) => {
                                app.push_toast(format!("Moved {n} path(s) to Trash."), false);
                                app.monitor_state.cached_apfs_volume = None;
                                app.monitor_state.start_storage_scan();
                            }
                            Err(e) => app.push_toast(e.to_string(), true),
                        }
                        app.monitor_state.confirm_trash_cache = None;
                    }
                    if secondary_button(ui, p, None, "Cancel").clicked() {
                        app.monitor_state.confirm_trash_cache = None;
                    }
                });
            });
    }
}
