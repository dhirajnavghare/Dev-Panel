//! Independent File Utilities & safe System / Network Utilities views.

use crate::app::DevPanelApp;
use crate::design_system::{
    Icon, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_META, TEXT_MONO, card, primary_button,
    secondary_button, section_header, segmented_tabs, status_badge, subtle_panel,
};
use crate::theme::{Palette, format_bytes};
use devpanel_core::file_utils::{
    BatchRenameRule, BinaryCompareResult, DiffKind, DiffLine, DirCompareItem, FileHashes,
    RenamePreviewItem, apply_batch_rename, apply_folder_sync, compare_binary_files,
    compare_directories, create_tar_gz_archive, create_zip_archive, diff_text_files,
    extract_tar_gz_safe, extract_zip_safe, has_7z_cli, hash_file_all, preview_batch_rename,
    preview_folder_sync,
};
use devpanel_core::system_utils::{
    HostEntry, SshHostAlias, SystemSummary, check_tcp_connectivity, collect_system_summary,
    flush_user_dns_cache, format_hosts_preview, inspect_certificate_file, list_ssh_aliases,
    list_ssh_public_keys, lookup_public_ip_on_demand, open_ssh_terminal, read_dns_config,
    read_hosts_file,
};
use egui::{Align, Layout, RichText, Ui};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileUtilTab {
    Compare,
    Hashes,
    BatchRename,
    Archives,
    FolderSync,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SysUtilTab {
    Overview,
    Network,
    Hosts,
    Certificates,
    Ssh,
}

pub enum FileUtilResult {
    TextDiff(Result<Vec<DiffLine>, String>),
    BinaryCompare(Result<BinaryCompareResult, String>),
    DirCompare(Result<Vec<DirCompareItem>, String>),
    Hashes(Result<FileHashes, String>),
    RenamePreview(Vec<RenamePreviewItem>),
    RenameApplied(Result<usize, String>),
    ArchiveOp(Result<String, String>),
    SyncPreview(Result<Vec<(PathBuf, &'static str)>, String>),
    SyncApplied(Result<usize, String>),
    Error(String),
}

pub struct UtilitiesState {
    pub file_tab: FileUtilTab,
    pub file_rx: Option<std::sync::mpsc::Receiver<FileUtilResult>>,
    pub file_busy_label: Option<String>,
    pub left_path: String,
    pub right_path: String,
    pub diff_lines: Option<Vec<DiffLine>>,
    pub bin_result: Option<BinaryCompareResult>,
    pub dir_diff: Option<Vec<DirCompareItem>>,

    pub hash_path: String,
    pub hashes: Option<FileHashes>,

    pub rename_dir: String,
    pub rename_rule: BatchRenameRule,
    pub rename_preview: Vec<RenamePreviewItem>,

    pub archive_src: String,
    pub archive_dst: String,
    pub seven_z_available: Option<bool>,

    pub sync_src: String,
    pub sync_dst: String,
    pub sync_plan: Vec<(PathBuf, &'static str)>,

    pub sys_tab: SysUtilTab,
    pub sys_summary: Option<SystemSummary>,
    pub sys_rx: Option<std::sync::mpsc::Receiver<SystemSummary>>,
    pub public_ip: Option<String>,
    pub public_ip_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    pub dns_text: Option<String>,
    pub tcp_host: String,
    pub tcp_port: String,
    pub tcp_result: Option<String>,
    pub tcp_rx: Option<std::sync::mpsc::Receiver<Result<u128, String>>>,
    pub hosts: Vec<HostEntry>,
    pub pending_hosts: Vec<HostEntry>,
    pub new_host_ip: String,
    pub new_host_name: String,
    pub hosts_preview: Option<String>,
    pub cert_path: String,
    pub cert_output: Option<String>,
    pub ssh_aliases: Vec<SshHostAlias>,
    pub ssh_pubkeys: Vec<String>,
}

impl Default for UtilitiesState {
    fn default() -> Self {
        Self {
            file_tab: FileUtilTab::Compare,
            file_rx: None,
            file_busy_label: None,
            left_path: String::new(),
            right_path: String::new(),
            diff_lines: None,
            bin_result: None,
            dir_diff: None,
            hash_path: String::new(),
            hashes: None,
            rename_dir: String::new(),
            rename_rule: BatchRenameRule {
                start_index: 1,
                ..Default::default()
            },
            rename_preview: Vec::new(),
            archive_src: String::new(),
            archive_dst: String::new(),
            seven_z_available: None,
            sync_src: String::new(),
            sync_dst: String::new(),
            sync_plan: Vec::new(),
            sys_tab: SysUtilTab::Overview,
            sys_summary: None,
            sys_rx: None,
            public_ip: None,
            public_ip_rx: None,
            dns_text: None,
            tcp_host: "localhost".into(),
            tcp_port: "8080".into(),
            tcp_result: None,
            tcp_rx: None,
            hosts: Vec::new(),
            pending_hosts: Vec::new(),
            new_host_ip: "127.0.0.1".into(),
            new_host_name: "local.test".into(),
            hosts_preview: None,
            cert_path: String::new(),
            cert_output: None,
            ssh_aliases: Vec::new(),
            ssh_pubkeys: Vec::new(),
        }
    }
}

// =========================================================================
// FILE UTILITIES
// =========================================================================

pub fn render_file_utils(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    // Drain completed background file utility jobs without blocking the GUI thread.
    if let Some(ref rx) = app.utils_state.file_rx
        && let Ok(res) = rx.try_recv()
    {
        app.utils_state.file_rx = None;
        app.utils_state.file_busy_label = None;
        match res {
            FileUtilResult::TextDiff(Ok(lines)) => app.utils_state.diff_lines = Some(lines),
            FileUtilResult::BinaryCompare(Ok(r)) => app.utils_state.bin_result = Some(r),
            FileUtilResult::DirCompare(Ok(r)) => app.utils_state.dir_diff = Some(r),
            FileUtilResult::Hashes(Ok(h)) => app.utils_state.hashes = Some(h),
            FileUtilResult::RenamePreview(items) => app.utils_state.rename_preview = items,
            FileUtilResult::RenameApplied(Ok(n)) => {
                app.push_toast(format!("Renamed {n} file(s)."), false);
                app.utils_state.rename_preview.clear();
            }
            FileUtilResult::ArchiveOp(Ok(msg)) => app.push_toast(msg, false),
            FileUtilResult::SyncPreview(Ok(plan)) => app.utils_state.sync_plan = plan,
            FileUtilResult::SyncApplied(Ok(n)) => {
                app.push_toast(format!("Synced {n} file(s)."), false);
                app.utils_state.sync_plan.clear();
            }
            FileUtilResult::TextDiff(Err(e))
            | FileUtilResult::BinaryCompare(Err(e))
            | FileUtilResult::DirCompare(Err(e))
            | FileUtilResult::Hashes(Err(e))
            | FileUtilResult::RenameApplied(Err(e))
            | FileUtilResult::ArchiveOp(Err(e))
            | FileUtilResult::SyncPreview(Err(e))
            | FileUtilResult::SyncApplied(Err(e))
            | FileUtilResult::Error(e) => app.push_toast(e, true),
        }
    }
    let file_busy = app.utils_state.file_rx.is_some();

    ui.horizontal_wrapped(|ui| {
        segmented_tabs(
            ui,
            p,
            &mut app.utils_state.file_tab,
            &[
                (FileUtilTab::Compare, Icon::Layers, "Compare"),
                (FileUtilTab::Hashes, Icon::Shield, "Hashes"),
                (FileUtilTab::BatchRename, Icon::Edit, "Batch Rename"),
                (FileUtilTab::Archives, Icon::Folder, "Archives"),
                (FileUtilTab::FolderSync, Icon::Refresh, "Folder Sync"),
            ],
        );
        if let Some(ref lbl) = app.utils_state.file_busy_label {
            ui.spinner();
            ui.label(RichText::new(lbl).size(TEXT_META).color(p.text_muted));
        }
    });
    ui.add_space(SPACE_SM);

    match app.utils_state.file_tab {
        FileUtilTab::Compare => {
            card(p).show(ui, |ui| {
                section_header(ui, p, "Compare Files or Directories", None);
                ui.add_space(SPACE_XS);
                path_picker_row(ui, p, "Left:", &mut app.utils_state.left_path, false);
                path_picker_row(ui, p, "Right:", &mut app.utils_state.right_path, false);
                ui.add_enabled_ui(!file_busy, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if primary_button(ui, p, Some(Icon::Layers), "Text Diff").clicked() {
                            let left = PathBuf::from(&app.utils_state.left_path);
                            let right = PathBuf::from(&app.utils_state.right_path);
                            spawn_file_job(
                                &mut app.utils_state,
                                "Diffing text files…",
                                move || {
                                    FileUtilResult::TextDiff(
                                        diff_text_files(&left, &right).map_err(|e| e.to_string()),
                                    )
                                },
                            );
                        }
                        if secondary_button(ui, p, Some(Icon::Cpu), "Binary Compare").clicked() {
                            let left = PathBuf::from(&app.utils_state.left_path);
                            let right = PathBuf::from(&app.utils_state.right_path);
                            spawn_file_job(
                                &mut app.utils_state,
                                "Comparing binary files…",
                                move || {
                                    FileUtilResult::BinaryCompare(
                                        compare_binary_files(&left, &right)
                                            .map_err(|e| e.to_string()),
                                    )
                                },
                            );
                        }
                        if secondary_button(ui, p, Some(Icon::Folder), "Compare Folders").clicked()
                        {
                            let left = PathBuf::from(&app.utils_state.left_path);
                            let right = PathBuf::from(&app.utils_state.right_path);
                            spawn_file_job(
                                &mut app.utils_state,
                                "Comparing folders…",
                                move || {
                                    FileUtilResult::DirCompare(
                                        compare_directories(&left, &right)
                                            .map_err(|e| e.to_string()),
                                    )
                                },
                            );
                        }
                    });
                });
            });
            if let Some(ref b) = app.utils_state.bin_result {
                ui.add_space(SPACE_XS);
                card(p).show(ui, |ui| {
                    status_badge(
                        ui,
                        if b.identical {
                            Icon::Check
                        } else {
                            Icon::Alert
                        },
                        if b.identical {
                            "Identical"
                        } else {
                            "Different"
                        },
                        if b.identical { p.ok } else { p.warn },
                    );
                    let off_str = match b.first_diff_offset {
                        Some(off) => format!("byte {off}"),
                        None => "none".into(),
                    };
                    ui.label(format!(
                        "Left: {} · Right: {} · First diff: {off_str}",
                        format_bytes(b.left_size),
                        format_bytes(b.right_size),
                    ));
                });
            }
            if let Some(ref lines) = app.utils_state.diff_lines {
                ui.add_space(SPACE_XS);
                card(p).show(ui, |ui| {
                    egui::ScrollArea::both()
                        .id_salt("file_diff_scroll")
                        .max_height(360.0)
                        .show(ui, |ui| {
                            for l in lines.iter().take(400) {
                                let (sym, col) = match l.kind {
                                    DiffKind::Equal => (" ", p.text_secondary),
                                    DiffKind::Added => ("+", p.ok),
                                    DiffKind::Removed => ("-", p.err),
                                };
                                ui.label(
                                    RichText::new(format!("{sym} {}", l.text))
                                        .monospace()
                                        .size(TEXT_MONO)
                                        .color(col),
                                );
                            }
                        });
                    if lines.len() > 400 {
                        ui.label(
                            RichText::new(format!("Showing first 400 of {} lines.", lines.len()))
                                .size(TEXT_CAPTION)
                                .color(p.text_muted),
                        );
                    }
                });
            }
            if let Some(ref dd) = app.utils_state.dir_diff {
                ui.add_space(SPACE_XS);
                card(p).show(ui, |ui| {
                    egui::ScrollArea::both()
                        .id_salt("dir_diff_scroll")
                        .max_height(320.0)
                        .show(ui, |ui| {
                            for it in dd.iter().take(200) {
                                let status_lbl = match it.status {
                                    devpanel_core::file_utils::DirCompareStatus::OnlyLeft => {
                                        "Only Left"
                                    }
                                    devpanel_core::file_utils::DirCompareStatus::OnlyRight => {
                                        "Only Right"
                                    }
                                    devpanel_core::file_utils::DirCompareStatus::Modified => {
                                        "Modified"
                                    }
                                };
                                ui.label(
                                    RichText::new(format!(
                                        "{status_lbl}: {}",
                                        it.rel_path.display()
                                    ))
                                    .monospace()
                                    .size(TEXT_CAPTION),
                                );
                            }
                        });
                    if dd.len() > 200 {
                        ui.label(
                            RichText::new(format!("Showing first 200 of {} entries.", dd.len()))
                                .size(TEXT_CAPTION)
                                .color(p.text_muted),
                        );
                    }
                });
            }
        }
        FileUtilTab::Hashes => {
            card(p).show(ui, |ui| {
                section_header(
                    ui,
                    p,
                    "File Checksums (SHA-256, SHA-512, MD5 legacy)",
                    Some("Streamed locally without uploading anything."),
                );
                path_picker_row(ui, p, "File:", &mut app.utils_state.hash_path, false);
                ui.add_enabled_ui(!file_busy, |ui| {
                    if primary_button(ui, p, Some(Icon::Shield), "Compute Hashes").clicked() {
                        let path = PathBuf::from(&app.utils_state.hash_path);
                        spawn_file_job(&mut app.utils_state, "Computing checksums…", move || {
                            FileUtilResult::Hashes(hash_file_all(&path).map_err(|e| e.to_string()))
                        });
                    }
                });
                if let Some(h) = app.utils_state.hashes.clone() {
                    ui.add_space(SPACE_SM);
                    for (lbl, val) in [
                        ("SHA-256", h.sha256),
                        ("SHA-512", h.sha512),
                        ("MD5 (legacy)", h.md5_legacy),
                    ] {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(lbl).strong());
                            let c_lbl = if app.is_recently_copied(lbl) {
                                "Copied!"
                            } else {
                                "Copy"
                            };
                            if crate::design_system::compact_button(ui, c_lbl).clicked() {
                                app.copy_with_feedback(ui.ctx(), lbl, val.clone(), "Copied hash.");
                            }
                        });
                        egui::ScrollArea::horizontal()
                            .id_salt(("hash_val", lbl))
                            .show(ui, |ui| {
                                ui.label(RichText::new(val).monospace().size(TEXT_CAPTION));
                            });
                    }
                }
            });
        }
        FileUtilTab::BatchRename => {
            card(p).show(ui, |ui| {
                section_header(
                    ui,
                    p,
                    "Batch Rename with Preview",
                    Some("Detects collisions before renaming anything."),
                );
                path_picker_row(ui, p, "Folder:", &mut app.utils_state.rename_dir, true);
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut app.utils_state.rename_rule.prefix)
                            .hint_text("Prefix")
                            .desired_width(100.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut app.utils_state.rename_rule.suffix)
                            .hint_text("Suffix")
                            .desired_width(100.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut app.utils_state.rename_rule.find)
                            .hint_text("Find")
                            .desired_width(100.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut app.utils_state.rename_rule.replace)
                            .hint_text("Replace")
                            .desired_width(100.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut app.utils_state.rename_rule.new_extension)
                            .hint_text("New ext")
                            .desired_width(80.0),
                    );
                    ui.checkbox(&mut app.utils_state.rename_rule.sequential, "Numbering");
                });
                ui.add_enabled_ui(!file_busy, |ui| {
                    ui.horizontal(|ui| {
                        if secondary_button(ui, p, Some(Icon::Search), "Preview Rename").clicked() {
                            let dir = PathBuf::from(&app.utils_state.rename_dir);
                            let rule = app.utils_state.rename_rule.clone();
                            spawn_file_job(
                                &mut app.utils_state,
                                "Scanning folder for rename…",
                                move || {
                                    let mut files = Vec::new();
                                    match std::fs::read_dir(&dir) {
                                        Ok(rd) => {
                                            for e in rd.flatten() {
                                                if e.path().is_file() {
                                                    files.push(e.path());
                                                }
                                            }
                                        }
                                        Err(e) => {
                                            return FileUtilResult::Error(format!(
                                                "Cannot read folder '{}': {e}",
                                                dir.display()
                                            ));
                                        }
                                    }
                                    files.sort();
                                    FileUtilResult::RenamePreview(preview_batch_rename(
                                        &files, &rule,
                                    ))
                                },
                            );
                        }
                        if !app.utils_state.rename_preview.is_empty()
                            && primary_button(ui, p, Some(Icon::Check), "Apply Rename").clicked()
                        {
                            let preview = app.utils_state.rename_preview.clone();
                            spawn_file_job(&mut app.utils_state, "Renaming files…", move || {
                                FileUtilResult::RenameApplied(
                                    apply_batch_rename(&preview, true).map_err(|e| e.to_string()),
                                )
                            });
                        }
                    });
                });
                for it in &app.utils_state.rename_preview {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{}  →  {}",
                                it.original
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy(),
                                it.new_name
                            ))
                            .monospace()
                            .size(TEXT_CAPTION)
                            .color(if it.collision {
                                p.err
                            } else {
                                p.text_secondary
                            }),
                        );
                        if it.collision {
                            status_badge(ui, Icon::Alert, "Collision", p.err);
                        }
                    });
                }
            });
        }
        FileUtilTab::Archives => {
            if app.utils_state.seven_z_available.is_none() {
                app.utils_state.seven_z_available = Some(has_7z_cli());
            }
            card(p).show(ui, |ui| {
                section_header(
                    ui,
                    p,
                    "Safe Archive Manager (ZIP, TAR.GZ)",
                    Some("Zip-Slip & path-traversal protected extraction."),
                );
                path_picker_row(ui, p, "Source:", &mut app.utils_state.archive_src, false);
                path_picker_row(ui, p, "Target:", &mut app.utils_state.archive_dst, false);
                ui.add_enabled_ui(!file_busy, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if primary_button(ui, p, Some(Icon::Plus), "Create ZIP").clicked() {
                            let src = PathBuf::from(&app.utils_state.archive_src);
                            let dst = PathBuf::from(&app.utils_state.archive_dst);
                            spawn_file_job(&mut app.utils_state, "Creating ZIP…", move || {
                                FileUtilResult::ArchiveOp(
                                    create_zip_archive(&[src], &dst)
                                        .map(|n| format!("Packed {n} file(s) into ZIP."))
                                        .map_err(|e| e.to_string()),
                                )
                            });
                        }
                        if secondary_button(ui, p, Some(Icon::Folder), "Extract ZIP").clicked() {
                            let src = PathBuf::from(&app.utils_state.archive_src);
                            let dst = PathBuf::from(&app.utils_state.archive_dst);
                            spawn_file_job(&mut app.utils_state, "Extracting ZIP…", move || {
                                FileUtilResult::ArchiveOp(
                                    extract_zip_safe(&src, &dst)
                                        .map(|n| format!("Extracted {n} file(s)."))
                                        .map_err(|e| e.to_string()),
                                )
                            });
                        }
                        if secondary_button(ui, p, Some(Icon::Plus), "Create TAR.GZ").clicked() {
                            let src = PathBuf::from(&app.utils_state.archive_src);
                            let dst = PathBuf::from(&app.utils_state.archive_dst);
                            spawn_file_job(&mut app.utils_state, "Creating TAR.GZ…", move || {
                                FileUtilResult::ArchiveOp(
                                    create_tar_gz_archive(&[src], &dst)
                                        .map(|n| format!("Packed {n} item(s) into tar.gz."))
                                        .map_err(|e| e.to_string()),
                                )
                            });
                        }
                        if secondary_button(ui, p, Some(Icon::Folder), "Extract TAR.GZ").clicked() {
                            let src = PathBuf::from(&app.utils_state.archive_src);
                            let dst = PathBuf::from(&app.utils_state.archive_dst);
                            spawn_file_job(
                                &mut app.utils_state,
                                "Extracting TAR.GZ…",
                                move || {
                                    FileUtilResult::ArchiveOp(
                                        extract_tar_gz_safe(&src, &dst)
                                            .map(|n| format!("Extracted {n} file(s)."))
                                            .map_err(|e| e.to_string()),
                                    )
                                },
                            );
                        }
                    });
                });
                let has_7z = app.utils_state.seven_z_available.unwrap_or(false);
                ui.label(
                    RichText::new(if has_7z {
                        "7z CLI detected on PATH."
                    } else {
                        "7z format unavailable (optional `p7zip` / `sevenzip` CLI not installed)."
                    })
                    .size(TEXT_CAPTION)
                    .color(p.text_muted),
                );
            });
        }
        FileUtilTab::FolderSync => {
            card(p).show(ui, |ui| {
                section_header(
                    ui,
                    p,
                    "Non-Destructive Folder Sync",
                    Some("Dry-run preview first. Copies missing or newer files; never deletes destination files."),
                );
                path_picker_row(ui, p, "Source:", &mut app.utils_state.sync_src, true);
                path_picker_row(ui, p, "Target:", &mut app.utils_state.sync_dst, true);
                ui.add_enabled_ui(!file_busy, |ui| {
                    ui.horizontal(|ui| {
                        if secondary_button(ui, p, Some(Icon::Search), "Preview Sync").clicked() {
                            let src = PathBuf::from(&app.utils_state.sync_src);
                            let dst = PathBuf::from(&app.utils_state.sync_dst);
                            spawn_file_job(
                                &mut app.utils_state,
                                "Calculating sync plan…",
                                move || {
                                    FileUtilResult::SyncPreview(
                                        preview_folder_sync(&src, &dst).map_err(|e| e.to_string()),
                                    )
                                },
                            );
                        }
                        if !app.utils_state.sync_plan.is_empty()
                            && primary_button(ui, p, Some(Icon::Check), "Apply Sync").clicked()
                        {
                            let src = PathBuf::from(&app.utils_state.sync_src);
                            let dst = PathBuf::from(&app.utils_state.sync_dst);
                            let plan = app.utils_state.sync_plan.clone();
                            spawn_file_job(&mut app.utils_state, "Syncing folders…", move || {
                                FileUtilResult::SyncApplied(
                                    apply_folder_sync(&src, &dst, &plan, true)
                                        .map_err(|e| e.to_string()),
                                )
                            });
                        }
                    });
                });
                for (rel, act) in app.utils_state.sync_plan.iter().take(100) {
                    ui.label(
                        RichText::new(format!("{act}: {}", rel.display()))
                            .monospace()
                            .size(TEXT_CAPTION),
                    );
                }
            });
        }
    }
}

fn spawn_file_job(
    state: &mut UtilitiesState,
    label: &str,
    work: impl FnOnce() -> FileUtilResult + Send + 'static,
) {
    let (tx, rx) = std::sync::mpsc::channel();
    state.file_busy_label = Some(label.to_string());
    state.file_rx = Some(rx);
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
}

// =========================================================================
// SYSTEM & NETWORK UTILITIES
// =========================================================================

pub fn render_system_utils(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    // Poll non-blocking background network lookups.
    if let Some(ref rx) = app.utils_state.public_ip_rx
        && let Ok(res) = rx.try_recv()
    {
        match res {
            Ok(ip) => app.utils_state.public_ip = Some(ip),
            Err(e) => app.push_toast(e, true),
        }
        app.utils_state.public_ip_rx = None;
    }
    if let Some(ref rx) = app.utils_state.tcp_rx
        && let Ok(res) = rx.try_recv()
    {
        app.utils_state.tcp_result = Some(match res {
            Ok(ms) => format!("Reachable in {ms} ms"),
            Err(e) => format!("Failed: {e}"),
        });
        app.utils_state.tcp_rx = None;
    }

    if let Some(ref rx) = app.utils_state.sys_rx
        && let Ok(summary) = rx.try_recv()
    {
        app.utils_state.sys_summary = Some(summary);
        app.utils_state.sys_rx = None;
    }

    if app.utils_state.sys_summary.is_none() && app.utils_state.sys_rx.is_none() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(collect_system_summary());
        });
        app.utils_state.sys_rx = Some(rx);
        app.utils_state.hosts = read_hosts_file();
        app.utils_state.ssh_aliases = list_ssh_aliases();
        app.utils_state.ssh_pubkeys = list_ssh_public_keys();
    }

    segmented_tabs(
        ui,
        p,
        &mut app.utils_state.sys_tab,
        &[
            (SysUtilTab::Overview, Icon::Cpu, "System"),
            (SysUtilTab::Network, Icon::Ports, "Network"),
            (SysUtilTab::Hosts, Icon::Edit, "Hosts"),
            (SysUtilTab::Certificates, Icon::Shield, "Certificates"),
            (SysUtilTab::Ssh, Icon::Command, "SSH"),
        ],
    );
    ui.add_space(SPACE_SM);

    match app.utils_state.sys_tab {
        SysUtilTab::Overview => {
            if let Some(sys) = app.utils_state.sys_summary.clone() {
                card(p).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        section_header(
                            ui,
                            p,
                            &format!("{} {} ({})", sys.os_name, sys.os_version, sys.host_name),
                            Some(&format!(
                                "{} CPU cores · uptime {}h {}m",
                                sys.cpu_count,
                                sys.uptime_seconds / 3600,
                                (sys.uptime_seconds % 3600) / 60
                            )),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if app.utils_state.sys_rx.is_some() {
                                ui.spinner();
                            } else if secondary_button(ui, p, Some(Icon::Refresh), "Refresh")
                                .clicked()
                            {
                                let (tx, rx) = std::sync::mpsc::channel();
                                std::thread::spawn(move || {
                                    let _ = tx.send(collect_system_summary());
                                });
                                app.utils_state.sys_rx = Some(rx);
                            }
                        });
                    });
                    ui.label(
                        RichText::new(format!(
                            "Memory: {} / {}  ·  Swap: {} / {}",
                            format_bytes(sys.used_memory_bytes),
                            format_bytes(sys.total_memory_bytes),
                            format_bytes(sys.used_swap_bytes),
                            format_bytes(sys.total_swap_bytes),
                        ))
                        .size(TEXT_BODY),
                    );
                    if let Some(ref b) = sys.battery_summary {
                        ui.label(
                            RichText::new(format!("Battery: {b}"))
                                .size(TEXT_META)
                                .color(p.text_secondary),
                        );
                    }
                });
                ui.add_space(SPACE_SM);
                card(p).show(ui, |ui| {
                    section_header(ui, p, "Disks", None);
                    for d in &sys.disks {
                        ui.label(
                            RichText::new(format!(
                                "{} ({}) — {} free of {}",
                                d.mount_point.display(),
                                d.fs_type,
                                format_bytes(d.available_bytes),
                                format_bytes(d.total_bytes),
                            ))
                            .monospace()
                            .size(TEXT_CAPTION),
                        );
                    }
                });
                ui.add_space(SPACE_SM);
                card(p).show(ui, |ui| {
                    section_header(ui, p, "User Login Items (~/Library/LaunchAgents)", None);
                    for item in &sys.login_items {
                        ui.label(RichText::new(item).monospace().size(TEXT_CAPTION));
                    }
                });
            } else {
                card(p).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Loading macOS system summary…");
                    });
                });
            }
        }
        SysUtilTab::Network => {
            card(p).show(ui, |ui| {
                section_header(ui, p, "Local & Optional Public IP", None);
                let local_ip = app
                    .utils_state
                    .sys_summary
                    .as_ref()
                    .and_then(|s| s.local_ip.as_deref())
                    .unwrap_or("unavailable");
                ui.label(
                    RichText::new(format!("Local IPv4: {local_ip}"))
                        .monospace()
                        .strong(),
                );
                ui.horizontal_wrapped(|ui| {
                    if app.utils_state.public_ip_rx.is_some() {
                        ui.spinner();
                        ui.label(RichText::new("Looking up public IP…").size(TEXT_META));
                    } else if secondary_button(
                        ui,
                        p,
                        Some(Icon::Ports),
                        "Lookup Public IP (on demand)",
                    )
                    .clicked()
                    {
                        let (tx, rx) = std::sync::mpsc::channel();
                        std::thread::spawn(move || {
                            let _ =
                                tx.send(lookup_public_ip_on_demand().map_err(|e| e.to_string()));
                        });
                        app.utils_state.public_ip_rx = Some(rx);
                    }
                    if secondary_button(ui, p, Some(Icon::Refresh), "Flush User DNS Cache")
                        .clicked()
                    {
                        match flush_user_dns_cache() {
                            Ok(msg) => app.push_toast(msg, false),
                            Err(e) => app.push_toast(e.to_string(), true),
                        }
                    }
                    if secondary_button(ui, p, Some(Icon::Search), "View DNS Config").clicked() {
                        app.utils_state.dns_text = Some(read_dns_config());
                    }
                });
                if let Some(ref pip) = app.utils_state.public_ip {
                    ui.label(
                        RichText::new(format!("Public IP: {pip}"))
                            .monospace()
                            .color(p.info),
                    );
                }
            });
            ui.add_space(SPACE_SM);
            card(p).show(ui, |ui| {
                section_header(ui, p, "TCP Connectivity Check", None);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut app.utils_state.tcp_host)
                            .desired_width(180.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut app.utils_state.tcp_port)
                            .desired_width(70.0),
                    );
                    if app.utils_state.tcp_rx.is_some() {
                        ui.spinner();
                    } else if primary_button(ui, p, Some(Icon::Check), "Test TCP").clicked()
                        && let Ok(port) = app.utils_state.tcp_port.trim().parse::<u16>()
                    {
                        let host = app.utils_state.tcp_host.clone();
                        let (tx, rx) = std::sync::mpsc::channel();
                        std::thread::spawn(move || {
                            let _ = tx.send(
                                check_tcp_connectivity(&host, port).map_err(|e| e.to_string()),
                            );
                        });
                        app.utils_state.tcp_rx = Some(rx);
                    }
                });
                if let Some(ref res) = app.utils_state.tcp_result {
                    ui.label(RichText::new(res).monospace().size(TEXT_META));
                }
            });
            if let Some(ref dns) = app.utils_state.dns_text {
                ui.add_space(SPACE_SM);
                card(p).show(ui, |ui| {
                    section_header(ui, p, "DNS Configuration", None);
                    egui::ScrollArea::vertical()
                        .max_height(220.0)
                        .show(ui, |ui| {
                            ui.label(RichText::new(dns).monospace().size(TEXT_CAPTION));
                        });
                });
            }
        }
        SysUtilTab::Hosts => {
            card(p).show(ui, |ui| {
                section_header(
                    ui,
                    p,
                    "/etc/hosts Viewer & Preview Generator",
                    Some("DevPanel never runs silent sudo. Preview changes below before applying manually with authorization."),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut app.utils_state.new_host_ip).hint_text("127.0.0.1").desired_width(120.0));
                    let hw = (ui.available_width() - 280.0).clamp(130.0, 240.0);
                    ui.add(egui::TextEdit::singleline(&mut app.utils_state.new_host_name).hint_text("local.test").desired_width(hw));
                    if secondary_button(ui, p, Some(Icon::Plus), "Add to Preview").clicked() {
                        let ip = app.utils_state.new_host_ip.trim();
                        let host = app.utils_state.new_host_name.trim();
                        let valid_ip = ip.parse::<std::net::IpAddr>().is_ok();
                        let valid_host = !host.is_empty()
                            && host.split_whitespace().all(|tok| {
                                tok.chars().all(|c| {
                                    c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')
                                })
                            });
                        if !valid_ip {
                            app.push_toast(format!("Invalid IP address '{ip}'."), true);
                        } else if !valid_host {
                            app.push_toast(format!("Invalid hostname '{host}'."), true);
                        } else {
                            app.utils_state.pending_hosts.push(HostEntry {
                                ip: ip.to_string(),
                                hostnames: host.to_string(),
                                comment: Some("DevPanel preview".into()),
                                enabled: true,
                            });
                            let mut combined = app.utils_state.hosts.clone();
                            combined.extend(app.utils_state.pending_hosts.iter().cloned());
                            app.utils_state.hosts_preview = Some(format_hosts_preview(&combined));
                        }
                    }
                    if secondary_button(ui, p, Some(Icon::Refresh), "Reload /etc/hosts").clicked() {
                        app.utils_state.hosts = read_hosts_file();
                        app.utils_state.pending_hosts.clear();
                        app.utils_state.hosts_preview = None;
                    }
                });
                for h in &app.utils_state.hosts {
                    ui.label(
                        RichText::new(format!(
                            "{}{}  {}",
                            if h.enabled { "" } else { "# " },
                            h.ip,
                            h.hostnames
                        ))
                        .monospace()
                        .size(TEXT_CAPTION)
                        .color(if h.enabled { p.text_primary } else { p.text_muted }),
                    );
                }
                if let Some(prev) = app.utils_state.hosts_preview.clone() {
                    subtle_panel(p).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if secondary_button(ui, p, Some(Icon::Copy), "Copy Preview").clicked() {
                                app.copy_with_feedback(
                                    ui.ctx(),
                                    "hosts_preview",
                                    prev.clone(),
                                    "Copied /etc/hosts preview.",
                                );
                            }
                            if secondary_button(ui, p, None, "Clear Preview").clicked() {
                                app.utils_state.pending_hosts.clear();
                                app.utils_state.hosts_preview = None;
                            }
                        });
                        ui.label(RichText::new(prev).monospace().size(TEXT_CAPTION));
                    });
                }
            });
        }
        SysUtilTab::Certificates => {
            card(p).show(ui, |ui| {
                section_header(
                    ui,
                    p,
                    "X.509 Certificate Inspector",
                    Some("Reads public metadata only. Private key files are strictly refused."),
                );
                path_picker_row(ui, p, "Cert:", &mut app.utils_state.cert_path, false);
                if primary_button(ui, p, Some(Icon::Shield), "Inspect Certificate").clicked() {
                    match inspect_certificate_file(&PathBuf::from(&app.utils_state.cert_path)) {
                        Ok(out) => app.utils_state.cert_output = Some(out),
                        Err(e) => app.push_toast(e.to_string(), true),
                    }
                }
                if let Some(ref out) = app.utils_state.cert_output {
                    subtle_panel(p).show(ui, |ui| {
                        ui.label(RichText::new(out).monospace().size(TEXT_CAPTION));
                    });
                }
            });
        }
        SysUtilTab::Ssh => {
            card(p).show(ui, |ui| {
                ui.horizontal(|ui| {
                    section_header(
                        ui,
                        p,
                        "SSH Host Aliases & Public Keys",
                        Some("Reads ~/.ssh/config and *.pub names only — private keys are never read or uploaded."),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if secondary_button(ui, p, Some(Icon::Logs), "Open ~/.ssh in Terminal")
                            .clicked()
                            && let Err(e) = open_ssh_terminal()
                        {
                            app.push_toast(e.to_string(), true);
                        }
                    });
                });
                ui.add_space(SPACE_XS);
                if app.utils_state.ssh_aliases.is_empty() {
                    ui.label(RichText::new("No explicit host aliases found in ~/.ssh/config.").color(p.text_muted));
                } else {
                    for a in &app.utils_state.ssh_aliases {
                        ui.label(
                            RichText::new(format!(
                                "{}  →  {}@{} (port {})",
                                a.alias,
                                a.user.as_deref().unwrap_or("default"),
                                a.hostname.as_deref().unwrap_or(&a.alias),
                                a.port.as_deref().unwrap_or("22")
                            ))
                            .monospace()
                            .size(TEXT_CAPTION),
                        );
                    }
                }
                ui.separator();
                ui.label(RichText::new("Public keys (.pub):").strong().size(TEXT_META));
                for k in &app.utils_state.ssh_pubkeys {
                    ui.label(RichText::new(k).monospace().size(TEXT_CAPTION));
                }
            });
        }
    }
}

fn path_picker_row(ui: &mut Ui, p: &Palette, label: &str, value: &mut String, pick_dir: bool) {
    let avail = ui.available_width();
    let btn_reserve = if pick_dir { 104.0 } else { 188.0 };
    if avail >= 420.0 {
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(52.0, 24.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.label(RichText::new(label).size(TEXT_META).color(p.text_muted));
                },
            );
            let input_w = (ui.available_width() - btn_reserve).clamp(110.0, 620.0);
            ui.add(
                egui::TextEdit::singleline(value)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(input_w),
            );
            if secondary_button(
                ui,
                p,
                Some(Icon::Folder),
                if pick_dir { "Folder…" } else { "File…" },
            )
            .clicked()
            {
                let picked = if pick_dir {
                    rfd::FileDialog::new().pick_folder()
                } else {
                    rfd::FileDialog::new().pick_file()
                };
                if let Some(pt) = picked {
                    *value = pt.to_string_lossy().into_owned();
                }
            }
            if !pick_dir
                && secondary_button(ui, p, Some(Icon::Folder), "Folder…").clicked()
                && let Some(pt) = rfd::FileDialog::new().pick_folder()
            {
                *value = pt.to_string_lossy().into_owned();
            }
        });
    } else {
        ui.label(RichText::new(label).size(TEXT_META).color(p.text_muted));
        ui.add(
            egui::TextEdit::singleline(value)
                .font(egui::TextStyle::Monospace)
                .desired_width(f32::INFINITY),
        );
        ui.horizontal_wrapped(|ui| {
            if secondary_button(
                ui,
                p,
                Some(Icon::Folder),
                if pick_dir { "Folder…" } else { "File…" },
            )
            .clicked()
            {
                let picked = if pick_dir {
                    rfd::FileDialog::new().pick_folder()
                } else {
                    rfd::FileDialog::new().pick_file()
                };
                if let Some(pt) = picked {
                    *value = pt.to_string_lossy().into_owned();
                }
            }
            if !pick_dir
                && secondary_button(ui, p, Some(Icon::Folder), "Folder…").clicked()
                && let Some(pt) = rfd::FileDialog::new().pick_folder()
            {
                *value = pt.to_string_lossy().into_owned();
            }
        });
    }
}
