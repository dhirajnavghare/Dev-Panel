use crate::app::{
    ActivityTab, ConfirmDelete, DevPanelApp, NavView, ProbeKindChoice, ProjectsTab, ServicesTab,
    SettingsSection,
};
use crate::design_system::{
    Icon, RADIUS_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_META, TEXT_MONO,
    TEXT_SECTION, clamped_modal_size, compact_button, danger_button, draw_icon, inset_panel,
    kbd_chip, modal_backdrop, primary_button, search_field, secondary_button, segmented_tabs,
    status_badge,
};
use crate::theme::Palette;
use devpanel_core::models::{
    ApprovalRecord, CommandSource, CustomAction, ProjectGroup, ReadinessProbe, ServiceConfig,
    StartProfile, SystemServiceDef, SystemServiceKind,
};
use devpanel_core::runtime::EngineCommand;
use devpanel_core::system::ConflictResolution;
use egui::{Align, Align2, Color32, CornerRadius, Layout, Margin, RichText, Stroke};
use std::collections::BTreeMap;
use std::path::PathBuf;
use uuid::Uuid;

pub fn render_all_modals(app: &mut DevPanelApp, ctx: &egui::Context, p: &Palette) {
    render_command_palette(app, ctx, p);
    render_quit_modal(app, ctx, p);
    render_service_editor(app, ctx, p);
    render_action_editor(app, ctx, p);
    render_sys_service_editor(app, ctx, p);
    render_lan_modal(app, ctx, p);
    render_conflict_modal(app, ctx, p);
    render_confirm_delete(app, ctx, p);
    render_group_modal(app, ctx, p);
    render_profile_modal(app, ctx, p);
}

fn render_command_palette(app: &mut DevPanelApp, ctx: &egui::Context, p: &Palette) {
    if !app.cmd_palette_open {
        return;
    }

    #[derive(Clone)]
    enum PaletteAction {
        Nav(NavView),
        ProjectsDiscover,
        ServicesSystem,
        ServicesLogs,
        ActivityDoctor,
        SettingsRuntimes,
        SettingsMcp,
        AddProject,
        StartAll,
        StopAll,
        RefreshEnv,
        RunDoctor,
        OpenWizard,
        StartProfile(String),
        StartService(String),
        StopService(String),
    }

    struct PaletteEntry {
        icon: Icon,
        category: &'static str,
        label: String,
        shortcut: Option<&'static str>,
        action: PaletteAction,
        accent: bool,
    }

    let mut entries: Vec<PaletteEntry> = vec![
        PaletteEntry {
            icon: Icon::Overview,
            category: "Navigate",
            label: "Overview Dashboard".into(),
            shortcut: Some("Cmd+1"),
            action: PaletteAction::Nav(NavView::Overview),
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Projects,
            category: "Navigate",
            label: "Projects Workspace".into(),
            shortcut: Some("Cmd+2"),
            action: PaletteAction::Nav(NavView::Projects),
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Search,
            category: "Navigate",
            label: "Discover Projects from Shell History".into(),
            shortcut: None,
            action: PaletteAction::ProjectsDiscover,
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Services,
            category: "Navigate",
            label: "Services Manager".into(),
            shortcut: Some("Cmd+3"),
            action: PaletteAction::Nav(NavView::Services),
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Layers,
            category: "Navigate",
            label: "System Services & Docker".into(),
            shortcut: None,
            action: PaletteAction::ServicesSystem,
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Logs,
            category: "Navigate",
            label: "Live Merged Logs".into(),
            shortcut: Some("Cmd+L"),
            action: PaletteAction::ServicesLogs,
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Ports,
            category: "Navigate",
            label: "Ports & Conflicts".into(),
            shortcut: Some("Cmd+4"),
            action: PaletteAction::Nav(NavView::Ports),
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Folder,
            category: "Navigate",
            label: "File Explorer".into(),
            shortcut: Some("Cmd+Shift+E"),
            action: PaletteAction::Nav(NavView::Files),
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Layers,
            category: "Navigate",
            label: "Workspaces".into(),
            shortcut: None,
            action: PaletteAction::Nav(NavView::Workspaces),
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Cpu,
            category: "Navigate",
            label: "Processes".into(),
            shortcut: Some("Cmd+Shift+P"),
            action: PaletteAction::Nav(NavView::Processes),
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Layers,
            category: "Navigate",
            label: "Installed Applications".into(),
            shortcut: None,
            action: PaletteAction::Nav(NavView::Apps),
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Copy,
            category: "Navigate",
            label: "Clipboard History".into(),
            shortcut: None,
            action: PaletteAction::Nav(NavView::Clipboard),
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Settings,
            category: "Navigate",
            label: "Developer Environment".into(),
            shortcut: None,
            action: PaletteAction::Nav(NavView::Environment),
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Folder,
            category: "Navigate",
            label: "Storage Analyzer".into(),
            shortcut: None,
            action: PaletteAction::Nav(NavView::Storage),
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Edit,
            category: "Navigate",
            label: "File Utilities (Diff, Hash, Rename, Archive, Sync)".into(),
            shortcut: None,
            action: PaletteAction::Nav(NavView::FileUtils),
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Info,
            category: "Navigate",
            label: "System & Network Utilities".into(),
            shortcut: None,
            action: PaletteAction::Nav(NavView::SystemUtils),
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Activity,
            category: "Navigate",
            label: "Activity History".into(),
            shortcut: Some("Cmd+5"),
            action: PaletteAction::Nav(NavView::Activity),
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Heart,
            category: "Navigate",
            label: "Health Doctor Diagnostics".into(),
            shortcut: Some("Cmd+Shift+H"),
            action: PaletteAction::ActivityDoctor,
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Settings,
            category: "Navigate",
            label: "Settings".into(),
            shortcut: Some("Cmd+,"),
            action: PaletteAction::Nav(NavView::Settings),
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Cpu,
            category: "Settings",
            label: "Runtime Versions (Node.js & Java)".into(),
            shortcut: None,
            action: PaletteAction::SettingsRuntimes,
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Shield,
            category: "Settings",
            label: "MCP Integration & Security".into(),
            shortcut: None,
            action: PaletteAction::SettingsMcp,
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Plus,
            category: "Action",
            label: "Add Project Folder…".into(),
            shortcut: Some("Cmd+O"),
            action: PaletteAction::AddProject,
            accent: true,
        },
        PaletteEntry {
            icon: Icon::Play,
            category: "Action",
            label: "Start All Approved Services".into(),
            shortcut: None,
            action: PaletteAction::StartAll,
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Stop,
            category: "Action",
            label: "Stop All Managed Services".into(),
            shortcut: None,
            action: PaletteAction::StopAll,
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Refresh,
            category: "Action",
            label: "Refresh Login Shell & Runtimes".into(),
            shortcut: None,
            action: PaletteAction::RefreshEnv,
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Wrench,
            category: "Action",
            label: "Run Environment Health Doctor".into(),
            shortcut: None,
            action: PaletteAction::RunDoctor,
            accent: false,
        },
        PaletteEntry {
            icon: Icon::Sparkle,
            category: "Action",
            label: "Open First-Run Setup Wizard".into(),
            shortcut: None,
            action: PaletteAction::OpenWizard,
            accent: false,
        },
    ];

    if let Some(ref snap) = app.snap {
        for prof in &snap.profiles {
            entries.push(PaletteEntry {
                icon: Icon::Sparkle,
                category: "Profile",
                label: format!("Launch {}", prof.name),
                shortcut: None,
                action: PaletteAction::StartProfile(prof.id.clone()),
                accent: true,
            });
        }
        for pr in &snap.projects {
            for s in &pr.services {
                entries.push(PaletteEntry {
                    icon: Icon::Play,
                    category: "Service",
                    label: format!("Start {} ({})", s.name, pr.name),
                    shortcut: None,
                    action: PaletteAction::StartService(s.id.clone()),
                    accent: false,
                });
                entries.push(PaletteEntry {
                    icon: Icon::Stop,
                    category: "Service",
                    label: format!("Stop {} ({})", s.name, pr.name),
                    shortcut: None,
                    action: PaletteAction::StopService(s.id.clone()),
                    accent: false,
                });
            }
        }
    }

    let q = app.cmd_palette_query.trim().to_lowercase();
    let filtered: Vec<PaletteEntry> = entries
        .into_iter()
        .filter(|e| {
            q.is_empty()
                || e.label.to_lowercase().contains(&q)
                || e.category.to_lowercase().contains(&q)
        })
        .collect();

    if !filtered.is_empty() {
        app.cmd_palette_idx = app.cmd_palette_idx.min(filtered.len() - 1);
    } else {
        app.cmd_palette_idx = 0;
    }

    let mut chosen: Option<PaletteAction> = None;
    let mut open = true;
    let mut kb_moved = false;
    let pointer_moved = ctx.input(|i| i.pointer.delta().length_sq() > 0.0);
    ctx.input(|i| {
        if i.key_pressed(egui::Key::ArrowDown) && !filtered.is_empty() {
            app.cmd_palette_idx = (app.cmd_palette_idx + 1) % filtered.len();
            kb_moved = true;
        }
        if i.key_pressed(egui::Key::ArrowUp) && !filtered.is_empty() {
            app.cmd_palette_idx = (app.cmd_palette_idx + filtered.len() - 1) % filtered.len();
            kb_moved = true;
        }
        if i.key_pressed(egui::Key::Escape) {
            open = false;
        }
        if i.key_pressed(egui::Key::Enter)
            && let Some(entry) = filtered.get(app.cmd_palette_idx)
        {
            chosen = Some(entry.action.clone());
        }
    });

    if modal_backdrop(ctx, p, "cmd_palette_scrim", true) {
        open = false;
    }
    let vp_h = ctx.content_rect().height();
    let pal_size = clamped_modal_size(ctx, egui::vec2(580.0, 410.0), 300.0, 260.0);
    let top_y = if vp_h < 580.0 { 24.0 } else { 76.0 };
    let list_max_h = (pal_size.y - 104.0).max(120.0);

    egui::Window::new("Command Palette")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, top_y))
        .fixed_size(pal_size)
        .frame(
            egui::Frame::new()
                .fill(p.bg_card)
                .stroke(Stroke::new(1.0, p.border_strong))
                .corner_radius(CornerRadius::same(RADIUS_LG))
                .inner_margin(Margin::same(SPACE_MD as i8))
                .shadow(ctx.global_style().visuals.window_shadow),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                draw_icon(ui, Icon::Search, 15.0, p.text_muted);
                let te = ui.add(
                    egui::TextEdit::singleline(&mut app.cmd_palette_query)
                        .hint_text("Type a command, screen, project, or service…")
                        .frame(egui::Frame::NONE)
                        .desired_width((ui.available_width() - 64.0).max(100.0)),
                );
                if app.cmd_palette_focus_pending || ctx.memory(|m| m.focused().is_none()) {
                    te.request_focus();
                    app.cmd_palette_focus_pending = false;
                }
                kbd_chip(ui, p, "Esc");
            });
            ui.add_space(SPACE_XS);
            ui.separator();
            ui.add_space(SPACE_XS);

            egui::ScrollArea::vertical()
                .id_salt("cmd_palette_list")
                .max_height(list_max_h)
                .show(ui, |ui| {
                    for (idx, entry) in filtered.iter().enumerate() {
                        let selected = idx == app.cmd_palette_idx;
                        let bg = if selected {
                            p.accent_soft
                        } else {
                            Color32::TRANSPARENT
                        };
                        let resp = egui::Frame::new()
                            .fill(bg)
                            .corner_radius(CornerRadius::same(7))
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    draw_icon(
                                        ui,
                                        entry.icon,
                                        14.0,
                                        if selected || entry.accent {
                                            p.accent
                                        } else {
                                            p.text_muted
                                        },
                                    );
                                    let right_reserve = if entry.shortcut.is_some() {
                                        132.0
                                    } else {
                                        78.0
                                    };
                                    let max_lbl_w =
                                        (ui.available_width() - right_reserve).max(90.0);
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(max_lbl_w, 0.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&entry.label)
                                                        .size(TEXT_BODY)
                                                        .color(if selected {
                                                            p.text_primary
                                                        } else if entry.accent {
                                                            p.accent
                                                        } else {
                                                            p.text_primary
                                                        }),
                                                )
                                                .truncate(),
                                            );
                                        },
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if let Some(sc) = entry.shortcut {
                                            kbd_chip(ui, p, sc);
                                        }
                                        ui.label(
                                            RichText::new(entry.category)
                                                .size(TEXT_CAPTION)
                                                .color(p.text_muted),
                                        );
                                    });
                                });
                            })
                            .response
                            .interact(egui::Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if selected && kb_moved {
                            resp.scroll_to_me(Some(Align::Center));
                        }
                        if resp.hovered() && pointer_moved {
                            app.cmd_palette_idx = idx;
                        }
                        if resp.clicked() {
                            chosen = Some(entry.action.clone());
                        }
                    }
                    if filtered.is_empty() {
                        ui.add_space(24.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("No matching commands or services.")
                                    .size(TEXT_BODY)
                                    .color(p.text_muted),
                            );
                        });
                    }
                });

            ui.add_space(SPACE_XS);
            ui.separator();
            ui.horizontal(|ui| {
                kbd_chip(ui, p, "↑↓");
                ui.label(
                    RichText::new("Navigate")
                        .size(TEXT_CAPTION)
                        .color(p.text_muted),
                );
                ui.add_space(SPACE_SM);
                kbd_chip(ui, p, "Enter");
                ui.label(RichText::new("Run").size(TEXT_CAPTION).color(p.text_muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if compact_button(ui, "Close").clicked() {
                        open = false;
                    }
                });
            });
        });

    if let Some(action) = chosen {
        match action {
            PaletteAction::Nav(view) => app.active_view = view,
            PaletteAction::ProjectsDiscover => {
                app.active_view = NavView::Projects;
                app.projects_tab = ProjectsTab::Discover;
            }
            PaletteAction::ServicesSystem => {
                app.active_view = NavView::Services;
                app.services_tab = ServicesTab::SystemAndDocker;
            }
            PaletteAction::ServicesLogs => {
                app.active_view = NavView::Services;
                app.services_tab = ServicesTab::LiveLogs;
            }
            PaletteAction::ActivityDoctor => {
                app.active_view = NavView::Activity;
                app.activity_tab = ActivityTab::HealthDoctor;
            }
            PaletteAction::SettingsRuntimes => {
                app.active_view = NavView::Settings;
                app.settings_section = SettingsSection::Runtimes;
            }
            PaletteAction::SettingsMcp => {
                app.active_view = NavView::Settings;
                app.settings_section = SettingsSection::McpIntegration;
            }
            PaletteAction::AddProject => app.open_folder_picker_add_project(),
            PaletteAction::StartAll => {
                app.set_busy("Starting approved services…");
                let _ = app.engine.send(EngineCommand::StartAll);
            }
            PaletteAction::StopAll => {
                app.set_busy("Stopping managed services…");
                let _ = app.engine.send(EngineCommand::StopAll);
            }
            PaletteAction::RefreshEnv => {
                app.set_busy("Refreshing login shell & runtimes…");
                let _ = app.engine.send(EngineCommand::RefreshRuntimesAndEnv);
            }
            PaletteAction::RunDoctor => {
                app.active_view = NavView::Activity;
                app.activity_tab = ActivityTab::HealthDoctor;
                app.set_busy("Running Health Doctor…");
                let _ = app.engine.send(EngineCommand::RunDoctor);
            }
            PaletteAction::OpenWizard => {
                app.onboarding_step = 0;
                app.onboarding_force_open = true;
            }
            PaletteAction::StartProfile(id) => {
                let _ = app
                    .engine
                    .send(EngineCommand::StartProfile { profile_id: id });
            }
            PaletteAction::StartService(id) => {
                let _ = app
                    .engine
                    .send(EngineCommand::StartService { service_id: id });
            }
            PaletteAction::StopService(id) => {
                let _ = app
                    .engine
                    .send(EngineCommand::StopService { service_id: id });
            }
        }
        app.cmd_palette_open = false;
    } else if !open {
        app.cmd_palette_open = false;
    }
}

fn render_quit_modal(app: &mut DevPanelApp, ctx: &egui::Context, p: &Palette) {
    if !app.quit_modal_open {
        return;
    }
    if modal_backdrop(ctx, p, "quit_scrim", true) {
        app.quit_modal_open = false;
        return;
    }
    let size = clamped_modal_size(ctx, egui::vec2(460.0, 200.0), 300.0, 160.0);
    let running = app.counts().running;
    egui::Window::new("Quit DevPanel")
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .fixed_size(size)
        .show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                draw_icon(ui, Icon::Alert, 18.0, p.warn);
                let headline = if running == 0 {
                    "No managed services are currently running".to_string()
                } else {
                    format!("{running} managed service(s) are still running")
                };
                ui.label(
                    RichText::new(headline)
                        .size(TEXT_SECTION)
                        .strong()
                        .color(p.text_primary),
                );
            });
            ui.add_space(SPACE_SM);
            ui.label(
                RichText::new(
                    "Choose whether to cleanly stop your supervised services before exiting, or detach and leave them running in the background.",
                )
                .size(TEXT_META)
                .color(p.text_secondary),
            );
            ui.add_space(SPACE_MD);
            ui.separator();
            ui.add_space(SPACE_XS);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.horizontal_wrapped(|ui| {
                    if danger_button(ui, p, Some(Icon::Stop), "Stop All & Quit").clicked() {
                        let _ = app.engine.send(EngineCommand::QuitStopAll);
                        app.quit_modal_open = false;
                    }
                    if secondary_button(ui, p, None, "Detach & Keep Running").clicked() {
                        let _ = app.engine.send(EngineCommand::QuitDetach);
                        app.quit_modal_open = false;
                    }
                    if secondary_button(ui, p, None, "Cancel").clicked() {
                        app.quit_modal_open = false;
                    }
                });
            });
        });
}

fn render_service_editor(app: &mut DevPanelApp, ctx: &egui::Context, p: &Palette) {
    let Some(mut ed) = app.service_editor.clone() else {
        return;
    };
    let mut keep_open = true;
    let other_services: Vec<(String, String)> = app
        .snap
        .as_ref()
        .map(|s| {
            s.projects
                .iter()
                .flat_map(|pr| pr.services.iter())
                .filter(|sv| sv.id != ed.service_id)
                .map(|sv| (sv.id.clone(), sv.name.clone()))
                .collect()
        })
        .unwrap_or_default();

    let _ = modal_backdrop(ctx, p, "svc_editor_scrim", false);
    let size = clamped_modal_size(ctx, egui::vec2(560.0, 560.0), 320.0, 320.0);
    let body_max_h = (size.y - 96.0).max(160.0);
    let mut submitted = false;
    let mut cancelled = false;

    egui::Window::new(if ed.is_new {
        "Add Service"
    } else {
        "Edit Service"
    })
    .open(&mut keep_open)
    .collapsible(false)
    .resizable(false)
    .order(egui::Order::Foreground)
    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
    .fixed_size(size)
    .show(ctx, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("svc_editor_scroll")
            .max_height(body_max_h)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;

                ui.label(
                    RichText::new("Service Name")
                        .size(TEXT_META)
                        .color(p.text_secondary),
                );
                ui.add(egui::TextEdit::singleline(&mut ed.name).desired_width(f32::INFINITY));

                ui.label(
                    RichText::new("Executable Command")
                        .size(TEXT_META)
                        .color(p.text_secondary),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut ed.command)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY),
                );

                ui.label(
                    RichText::new("Arguments (space-separated, quotes supported)")
                        .size(TEXT_META)
                        .color(p.text_secondary),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut ed.args_text)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY),
                );

                ui.checkbox(
                    &mut ed.use_shell,
                    "Execute via /bin/sh -c (explicit approval required)",
                );

                ui.label(
                    RichText::new("Working Directory")
                        .size(TEXT_META)
                        .color(p.text_secondary),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut ed.cwd)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY),
                );

                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Port:")
                            .size(TEXT_META)
                            .color(p.text_secondary),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut ed.port_text)
                            .hint_text("3000")
                            .desired_width(84.0),
                    );
                    ui.label(
                        RichText::new("URL (optional):")
                            .size(TEXT_META)
                            .color(p.text_secondary),
                    );
                    let url_w = (ui.available_width() - 4.0).max(160.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut ed.url)
                            .hint_text("http://127.0.0.1:3000")
                            .font(egui::TextStyle::Monospace)
                            .desired_width(url_w),
                    );
                });

                ui.label(
                    RichText::new(".env File Path (relative or absolute)")
                        .size(TEXT_META)
                        .color(p.text_secondary),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut ed.env_file)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY),
                );

                ui.label(
                    RichText::new("Extra Environment Variables (KEY=VALUE per line)")
                        .size(TEXT_META)
                        .color(p.text_secondary),
                );
                ui.add(
                    egui::TextEdit::multiline(&mut ed.env_text)
                        .font(egui::TextStyle::Monospace)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );

                ui.add_space(SPACE_XS);
                ui.separator();
                ui.label(
                    RichText::new("Readiness Probe")
                        .size(TEXT_BODY)
                        .strong()
                        .color(p.text_primary),
                );
                segmented_tabs(
                    ui,
                    p,
                    &mut ed.probe_kind,
                    &[
                        (ProbeKindChoice::None, Icon::Close, "None"),
                        (ProbeKindChoice::Tcp, Icon::Ports, "TCP"),
                        (ProbeKindChoice::Http, Icon::ExternalLink, "HTTP"),
                    ],
                );
                if ed.probe_kind != ProbeKindChoice::None {
                    ui.add(
                        egui::TextEdit::singleline(&mut ed.probe_target)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY)
                            .hint_text(if ed.probe_kind == ProbeKindChoice::Tcp {
                                "127.0.0.1:8080"
                            } else {
                                "http://127.0.0.1:8080/health"
                            }),
                    );
                }

                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Crash Recovery Policy")
                            .size(TEXT_META)
                            .color(p.text_secondary),
                    );
                    segmented_tabs(
                        ui,
                        p,
                        &mut ed.restart_policy,
                        &[
                            (
                                devpanel_core::models::RestartPolicy::Disabled,
                                Icon::Stop,
                                "Off",
                            ),
                            (
                                devpanel_core::models::RestartPolicy::OnFailure,
                                Icon::Alert,
                                "On Failure",
                            ),
                            (
                                devpanel_core::models::RestartPolicy::Always,
                                Icon::Restart,
                                "Always",
                            ),
                        ],
                    );
                });

                if !other_services.is_empty() {
                    ui.add_space(SPACE_XS);
                    ui.separator();
                    ui.label(
                        RichText::new("Dependencies (started & probed first)")
                            .size(TEXT_BODY)
                            .strong()
                            .color(p.text_primary),
                    );
                    ui.horizontal_wrapped(|ui| {
                        for (id, name) in &other_services {
                            let mut checked = ed.depends_on.contains(id);
                            if ui.checkbox(&mut checked, name).changed() {
                                if checked {
                                    ed.depends_on.insert(id.clone());
                                } else {
                                    ed.depends_on.remove(id);
                                }
                            }
                        }
                    });
                }

                ui.add_space(SPACE_XS);
                inset_panel(p).show(ui, |ui| {
                    ui.checkbox(
                        &mut ed.approve_on_save,
                        RichText::new("Approve this exact command hash for execution")
                            .size(TEXT_META)
                            .strong()
                            .color(p.warn),
                    );
                });
            });

        ui.add_space(SPACE_XS);
        ui.separator();
        ui.add_space(SPACE_XS);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if primary_button(ui, p, Some(Icon::Check), "Save Service").clicked() {
                submitted = true;
            }
            if secondary_button(ui, p, None, "Cancel").clicked() {
                cancelled = true;
            }
        });
    });
    if cancelled {
        keep_open = false;
    }

    if submitted {
        let mut env = BTreeMap::new();
        for line in ed.env_text.lines() {
            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim();
                if !key.is_empty() {
                    env.insert(key.to_string(), v.trim().to_string());
                }
            }
        }
        if ed.name.trim().is_empty() || ed.command.trim().is_empty() {
            app.push_toast("Service name and command are required.", true);
            app.service_editor = Some(ed);
            return;
        }
        let port = if ed.port_text.trim().is_empty() {
            None
        } else {
            match ed.port_text.trim().parse::<u16>().ok().filter(|&v| v > 0) {
                Some(v) => Some(v),
                None => {
                    app.push_toast("Enter a valid port number (1–65535).", true);
                    app.service_editor = Some(ed);
                    return;
                }
            }
        };
        let probe = match ed.probe_kind {
            ProbeKindChoice::None => None,
            ProbeKindChoice::Tcp => {
                let (h, prt) = ed
                    .probe_target
                    .rsplit_once(':')
                    .unwrap_or(("127.0.0.1", ed.probe_target.as_str()));
                match prt.trim().parse::<u16>().ok().filter(|&pnum| pnum > 0) {
                    Some(pnum) => Some(ReadinessProbe::Tcp {
                        host: h.trim().to_string(),
                        port: pnum,
                        timeout_ms: 1_500,
                        interval_ms: 500,
                        max_wait_ms: 20_000,
                    }),
                    None => {
                        app.push_toast(
                            "Invalid TCP probe port. Use host:port (e.g. 127.0.0.1:5432).",
                            true,
                        );
                        app.service_editor = Some(ed);
                        return;
                    }
                }
            }
            ProbeKindChoice::Http => Some(ReadinessProbe::Http {
                url: ed.probe_target.trim().to_string(),
                expected_status_min: 200,
                expected_status_max: 399,
                timeout_ms: 2_000,
                interval_ms: 500,
                max_wait_ms: 20_000,
            }),
        };
        let existing = if ed.is_new {
            None
        } else {
            app.snap.as_ref().and_then(|s| {
                s.projects
                    .iter()
                    .flat_map(|pr| pr.services.iter())
                    .find(|sv| sv.id == ed.service_id)
                    .cloned()
            })
        };
        let parsed_args = split_cli_args(&ed.args_text);
        let mut svc = ServiceConfig {
            id: ed.service_id.clone(),
            project_id: ed.project_id.clone(),
            name: ed.name.trim().to_string(),
            stack: existing.as_ref().and_then(|e| e.stack.clone()),
            command: ed.command.trim().to_string(),
            args: parsed_args,
            use_shell: ed.use_shell,
            cwd: PathBuf::from(ed.cwd.trim()),
            port,
            url: if ed.url.trim().is_empty() {
                port.map(|v| format!("http://127.0.0.1:{v}"))
            } else {
                Some(ed.url.trim().to_string())
            },
            env,
            env_file: if ed.env_file.trim().is_empty() {
                None
            } else {
                Some(PathBuf::from(ed.env_file.trim()))
            },
            depends_on: ed.depends_on.iter().cloned().collect(),
            readiness_probe: probe,
            restart_policy: Some(ed.restart_policy),
            lan_config: existing
                .as_ref()
                .map(|e| e.lan_config.clone())
                .unwrap_or_default(),
            source: ed.source,
            approval: existing
                .as_ref()
                .map(|e| e.approval.clone())
                .unwrap_or_default(),
            auto_open_browser: existing.as_ref().is_some_and(|e| e.auto_open_browser),
            color_hint: existing.as_ref().and_then(|e| e.color_hint.clone()),
        };
        app.workbench_cache.remove(&ed.project_id);
        app.expo_info_cache.remove(&ed.project_id);
        if ed.is_new {
            if ed.approve_on_save {
                devpanel_core::security::approval::approve_service(
                    &mut svc,
                    Some("Approved on create".into()),
                );
            }
            let _ = app.engine.send(EngineCommand::AddService {
                project_id: ed.project_id.clone(),
                service: svc,
            });
        } else {
            let _ = app.engine.send(EngineCommand::UpdateService {
                service: svc,
                approve_now: ed.approve_on_save,
            });
        }
        app.service_editor = None;
        return;
    }

    if keep_open && app.service_editor.is_some() {
        app.service_editor = Some(ed);
    } else {
        app.service_editor = None;
    }
}

fn render_action_editor(app: &mut DevPanelApp, ctx: &egui::Context, p: &Palette) {
    let Some(mut ed) = app.action_editor.clone() else {
        return;
    };
    let mut keep_open = true;
    let _ = modal_backdrop(ctx, p, "action_editor_scrim", false);
    let size = clamped_modal_size(ctx, egui::vec2(480.0, 380.0), 300.0, 260.0);
    let body_max_h = (size.y - 96.0).max(120.0);
    let mut submitted = false;
    let mut cancelled = false;
    egui::Window::new("Add Custom Action")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .fixed_size(size)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("action_editor_scroll")
                .max_height(body_max_h)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.label(
                        RichText::new("Name")
                            .size(TEXT_META)
                            .color(p.text_secondary),
                    );
                    ui.add(egui::TextEdit::singleline(&mut ed.name).desired_width(f32::INFINITY));
                    ui.label(
                        RichText::new("Description (optional)")
                            .size(TEXT_META)
                            .color(p.text_secondary),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut ed.description)
                            .desired_width(f32::INFINITY),
                    );
                    ui.label(
                        RichText::new("Command")
                            .size(TEXT_META)
                            .color(p.text_secondary),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut ed.command)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY),
                    );
                    ui.label(
                        RichText::new("Arguments (space-separated, quotes supported)")
                            .size(TEXT_META)
                            .color(p.text_secondary),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut ed.args_text)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY),
                    );
                    ui.checkbox(&mut ed.use_shell, "Run via /bin/sh -c");
                    ui.checkbox(&mut ed.approve_on_save, "Approve this action on save");
                });
            ui.add_space(SPACE_XS);
            ui.separator();
            ui.add_space(SPACE_XS);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let can_save = !ed.name.trim().is_empty() && !ed.command.trim().is_empty();
                ui.add_enabled_ui(can_save, |ui| {
                    if primary_button(ui, p, Some(Icon::Check), "Save Action").clicked() {
                        submitted = true;
                    }
                });
                if secondary_button(ui, p, None, "Cancel").clicked() {
                    cancelled = true;
                }
            });
        });
    if cancelled {
        keep_open = false;
    }
    if submitted {
        let desc = ed.description.trim();
        let act = CustomAction {
            id: ed.id.clone(),
            name: ed.name.trim().to_string(),
            description: (!desc.is_empty()).then(|| desc.to_string()),
            command: ed.command.trim().to_string(),
            args: split_cli_args(&ed.args_text),
            use_shell: ed.use_shell,
            cwd: None,
            stack_filter: Vec::new(),
            env: BTreeMap::new(),
            dangerous: false,
            source: CommandSource::UserCreated,
            approval: ApprovalRecord::default(),
        };
        let _ = app.engine.send(EngineCommand::SaveCustomAction {
            project_id: ed.project_id.clone(),
            action: act,
            approve_now: ed.approve_on_save,
        });
        app.action_editor = None;
        return;
    }
    if keep_open && app.action_editor.is_some() {
        app.action_editor = Some(ed);
    } else {
        app.action_editor = None;
    }
}

fn render_sys_service_editor(app: &mut DevPanelApp, ctx: &egui::Context, p: &Palette) {
    let Some(mut ed) = app.sys_service_editor.clone() else {
        return;
    };
    let mut keep_open = true;
    let _ = modal_backdrop(ctx, p, "sys_svc_editor_scrim", false);
    let size = clamped_modal_size(ctx, egui::vec2(500.0, 410.0), 300.0, 260.0);
    let body_max_h = (size.y - 96.0).max(120.0);
    let mut submitted = false;
    let mut cancelled = false;
    egui::Window::new("Add User-Defined System Service")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .fixed_size(size)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("sys_svc_editor_scroll")
                .max_height(body_max_h)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.label(
                        RichText::new("Display Name")
                            .size(TEXT_META)
                            .color(p.text_secondary),
                    );
                    ui.add(egui::TextEdit::singleline(&mut ed.name).desired_width(f32::INFINITY));
                    segmented_tabs(
                        ui,
                        p,
                        &mut ed.kind,
                        &[
                            (SystemServiceKind::LaunchAgent, Icon::Layers, "LaunchAgent"),
                            (SystemServiceKind::Homebrew, Icon::Terminal, "Homebrew"),
                            (
                                SystemServiceKind::ExternalProbe,
                                Icon::Ports,
                                "External Probe",
                            ),
                        ],
                    );
                    match ed.kind {
                        SystemServiceKind::LaunchAgent => {
                            ui.label(
                                RichText::new("LaunchAgent Label")
                                    .size(TEXT_META)
                                    .color(p.text_secondary),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut ed.launchd_label)
                                    .hint_text("com.example.service")
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(f32::INFINITY),
                            );
                            ui.label(
                                RichText::new("Plist Path (optional)")
                                    .size(TEXT_META)
                                    .color(p.text_secondary),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut ed.plist_path)
                                    .hint_text("~/Library/LaunchAgents/com.example.service.plist")
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(f32::INFINITY),
                            );
                        }
                        SystemServiceKind::Homebrew => {
                            ui.label(
                                RichText::new("Homebrew Formula")
                                    .size(TEXT_META)
                                    .color(p.text_secondary),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut ed.brew_formula)
                                    .hint_text("redis")
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(f32::INFINITY),
                            );
                        }
                        SystemServiceKind::ExternalProbe => {}
                    }
                    ui.label(
                        RichText::new("URL (optional)")
                            .size(TEXT_META)
                            .color(p.text_secondary),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut ed.url)
                            .hint_text("http://127.0.0.1:8080")
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY),
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("Port:")
                                .size(TEXT_META)
                                .color(p.text_secondary),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut ed.port_text)
                                .hint_text("5432")
                                .desired_width(80.0),
                        );
                        ui.label(
                            RichText::new("HTTP Probe:")
                                .size(TEXT_META)
                                .color(p.text_secondary),
                        );
                        let pw = (ui.available_width() - 4.0).max(140.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut ed.probe_url)
                                .hint_text("http://127.0.0.1:8080/health")
                                .desired_width(pw),
                        );
                    });
                });
            ui.add_space(SPACE_XS);
            ui.separator();
            ui.add_space(SPACE_XS);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!ed.name.trim().is_empty(), |ui| {
                    if primary_button(ui, p, Some(Icon::Check), "Save Service").clicked() {
                        submitted = true;
                    }
                });
                if secondary_button(ui, p, None, "Cancel").clicked() {
                    cancelled = true;
                }
            });
        });
    if cancelled {
        keep_open = false;
    }
    if submitted {
        let port = if ed.port_text.trim().is_empty() {
            None
        } else {
            match ed.port_text.trim().parse::<u16>().ok().filter(|&v| v > 0) {
                Some(v) => Some(v),
                None => {
                    app.push_toast("Enter a valid port number (1–65535).", true);
                    app.sys_service_editor = Some(ed);
                    return;
                }
            }
        };
        let probe = if !ed.probe_url.trim().is_empty() {
            Some(ReadinessProbe::Http {
                url: ed.probe_url.trim().to_string(),
                expected_status_min: 200,
                expected_status_max: 399,
                timeout_ms: 1_500,
                interval_ms: 500,
                max_wait_ms: 10_000,
            })
        } else {
            port.map(|pnum| ReadinessProbe::Tcp {
                host: "127.0.0.1".into(),
                port: pnum,
                timeout_ms: 1_500,
                interval_ms: 500,
                max_wait_ms: 10_000,
            })
        };
        let def = SystemServiceDef {
            id: format!("sys-user-{}", Uuid::new_v4().simple()),
            name: ed.name.trim().to_string(),
            kind: ed.kind,
            launchd_label: (!ed.launchd_label.trim().is_empty())
                .then(|| ed.launchd_label.trim().to_string()),
            brew_formula: (!ed.brew_formula.trim().is_empty())
                .then(|| ed.brew_formula.trim().to_string()),
            plist_path: (!ed.plist_path.trim().is_empty())
                .then(|| PathBuf::from(ed.plist_path.trim())),
            port,
            url: (!ed.url.trim().is_empty()).then(|| ed.url.trim().to_string()),
            readiness_probe: probe,
            description: Some("User-defined system service".into()),
        };
        let _ = app.engine.send(EngineCommand::AddUserSystemService { def });
        app.sys_service_editor = None;
        return;
    }
    if keep_open && app.sys_service_editor.is_some() {
        app.sys_service_editor = Some(ed);
    } else {
        app.sys_service_editor = None;
    }
}

fn render_lan_modal(app: &mut DevPanelApp, ctx: &egui::Context, p: &Palette) {
    let Some(mut lm) = app.lan_modal.clone() else {
        return;
    };
    if modal_backdrop(ctx, p, "lan_scrim", true) {
        app.lan_modal = None;
        return;
    }
    let size = clamped_modal_size(ctx, egui::vec2(420.0, 480.0), 300.0, 280.0);
    let qr_target = (size.x - 100.0).clamp(140.0, 220.0);
    let body_max_h = (size.y - 96.0).max(160.0);
    let mut keep_open = true;
    egui::Window::new(format!("LAN QR — {}", lm.service_name))
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .fixed_size(size)
        .show(ctx, |ui| {
            if let Some(ref qr) = lm.qr {
                egui::ScrollArea::vertical()
                    .id_salt("lan_qr_scroll")
                    .max_height(body_max_h)
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            status_badge(ui, Icon::QrCode, "Exposed on Local Network", p.warn);
                            ui.add_space(SPACE_SM);
                            let module_px = (qr_target / qr.size as f32).clamp(2.5, 10.0);
                            let quiet = 4;
                            let total_px = (qr.size + quiet * 2) as f32 * module_px;
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(total_px, total_px),
                                egui::Sense::hover(),
                            );
                            ui.painter().rect_filled(rect, 8.0, Color32::WHITE);
                            ui.painter().rect_stroke(
                                rect,
                                8.0,
                                Stroke::new(1.0, p.border_strong),
                                egui::StrokeKind::Inside,
                            );
                            for y in 0..qr.size {
                                for x in 0..qr.size {
                                    if qr.is_dark(x, y) {
                                        let cell = egui::Rect::from_min_size(
                                            rect.min
                                                + egui::vec2(
                                                    (x + quiet) as f32 * module_px,
                                                    (y + quiet) as f32 * module_px,
                                                ),
                                            egui::vec2(module_px, module_px),
                                        );
                                        ui.painter().rect_filled(cell, 0.0, Color32::BLACK);
                                    }
                                }
                            }
                            ui.add_space(SPACE_SM);
                            ui.label(
                                RichText::new(&qr.payload)
                                    .monospace()
                                    .size(TEXT_MONO)
                                    .strong()
                                    .color(p.text_primary),
                            );
                            ui.add_space(SPACE_SM);
                            let scan_hint = if qr.payload.starts_with("exp://") {
                                "Scan with Camera (iOS) or Expo Go (Android). Metro uses REACT_NATIVE_PACKAGER_HOSTNAME so your Mac's Wi-Fi IP is advertised cleanly."
                            } else {
                                "Scan with your phone's Camera or open this URL on any device connected to the same Wi-Fi network. Click 'Restore Localhost' anytime to revert to 127.0.0.1."
                            };
                            ui.label(
                                RichText::new(scan_hint)
                                    .size(TEXT_CAPTION)
                                    .color(p.text_muted),
                            );
                        });
                    });
                ui.add_space(SPACE_XS);
                ui.separator();
                ui.add_space(SPACE_XS);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, p, Some(Icon::Shield), "Restore Localhost").clicked() {
                        let _ = app.engine.send(EngineCommand::RestoreLocalhostForService {
                            service_id: lm.service_id.clone(),
                        });
                        app.lan_modal = None;
                    }
                    if secondary_button(ui, p, Some(Icon::Copy), "Copy URL").clicked() {
                        app.copy_with_feedback(
                            ctx,
                            "lan_qr_url",
                            qr.payload.clone(),
                            "Copied LAN URL.",
                        );
                    }
                });
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("lan_confirm_scroll")
                    .max_height(body_max_h)
                    .show(ui, |ui| {
                        inset_panel(p).show(ui, |ui| {
                            ui.horizontal_top(|ui| {
                                draw_icon(ui, Icon::Shield, 16.0, p.warn);
                                ui.label(
                                    RichText::new("Security Confirmation Required")
                                        .size(TEXT_BODY)
                                        .strong()
                                        .color(p.warn),
                                );
                            });
                            ui.add_space(SPACE_XS);
                            ui.label(
                                RichText::new(format!(
                                    "Exposing '{}' will bind it to 0.0.0.0:{} and make it reachable from other devices on your local network ({}).",
                                    lm.service_name, lm.port, lm.lan_ip
                                ))
                                .size(TEXT_BODY)
                                .color(p.text_primary),
                            );
                        });
                        ui.add_space(SPACE_SM);
                        ui.label(
                            RichText::new(
                                "Only expose trusted local development servers on networks you control. DevPanel automatically restores localhost binding when the service stops or when you click 'Restore Localhost'.",
                            )
                            .size(TEXT_META)
                            .color(p.text_secondary),
                        );
                    });
                ui.add_space(SPACE_XS);
                ui.separator();
                ui.add_space(SPACE_XS);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, p, Some(Icon::QrCode), "Confirm & Expose on LAN")
                        .clicked()
                    {
                        let _ = app.engine.send(EngineCommand::EnableLanForService {
                            service_id: lm.service_id.clone(),
                            confirmed: true,
                        });
                    }
                    if secondary_button(ui, p, None, "Cancel").clicked() {
                        app.lan_modal = None;
                    }
                });
            }
        });
    if !keep_open {
        app.lan_modal = None;
    } else if app.lan_modal.is_some() {
        if let Some(ref current) = app.lan_modal {
            lm.active_plan = current.active_plan.clone();
            lm.qr = current.qr.clone();
        }
        app.lan_modal = Some(lm);
    }
}

fn render_conflict_modal(app: &mut DevPanelApp, ctx: &egui::Context, p: &Palette) {
    let Some(mut cm) = app.conflict_modal.clone() else {
        return;
    };
    if modal_backdrop(ctx, p, "conflict_scrim", true) {
        app.conflict_modal = None;
        return;
    }
    let size = clamped_modal_size(ctx, egui::vec2(500.0, 270.0), 300.0, 200.0);
    let mut keep_open = true;
    egui::Window::new(format!("Resolve Port {} Conflict", cm.listener.port))
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .fixed_size(size)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("conflict_scroll")
                .max_height((size.y - 52.0).max(120.0))
                .show(ui, |ui| {
                    inset_panel(p).show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            draw_icon(ui, Icon::Alert, 16.0, p.warn);
                            ui.label(
                                RichText::new(format!(
                                    "Port {} is already in use by '{}' (PID {})",
                                    cm.listener.port, cm.listener.process_name, cm.listener.pid
                                ))
                                .size(TEXT_BODY)
                                .strong()
                                .color(p.text_primary),
                            );
                        });
                    });
                    if let (Some(sid), Some(sug)) =
                        (cm.conflicting_service_id.clone(), cm.suggested_port)
                    {
                        ui.add_space(SPACE_SM);
                        if primary_button(
                            ui,
                            p,
                            Some(Icon::Check),
                            &format!("Switch service to free port {sug} (Recommended)"),
                        )
                        .clicked()
                        {
                            let _ = app.engine.send(EngineCommand::ResolvePortConflict {
                                resolution: ConflictResolution::SwitchPort {
                                    service_id: sid,
                                    new_port: sug,
                                },
                                confirmed: true,
                            });
                            app.conflict_modal = None;
                            return;
                        }
                    }
                    ui.add_space(SPACE_MD);
                    if cm.listener.is_owned_by_current_user {
                        if let Some(ident) = cm.listener.identity {
                            ui.checkbox(
                                &mut cm.confirmed_stop,
                                "Confirm sending SIGTERM to this user-owned process",
                            );
                            ui.add_space(SPACE_XS);
                            ui.add_enabled_ui(cm.confirmed_stop, |ui| {
                                if danger_button(
                                    ui,
                                    p,
                                    Some(Icon::Stop),
                                    "Stop Conflicting Process",
                                )
                                .clicked()
                                {
                                    let _ = app.engine.send(EngineCommand::ResolvePortConflict {
                                        resolution: ConflictResolution::StopOwnedProcess {
                                            identity: ident,
                                            port: cm.listener.port,
                                        },
                                        confirmed: true,
                                    });
                                    app.conflict_modal = None;
                                }
                            });
                        }
                    } else {
                        ui.label(
                            RichText::new(
                                "This process belongs to another user or system account. DevPanel will never use sudo to stop it.",
                            )
                            .color(p.warn)
                            .size(TEXT_META),
                        );
                    }
                });
        });
    if keep_open && app.conflict_modal.is_some() {
        app.conflict_modal = Some(cm);
    } else {
        app.conflict_modal = None;
    }
}

fn render_confirm_delete(app: &mut DevPanelApp, ctx: &egui::Context, p: &Palette) {
    let Some(cd) = app.confirm_delete.clone() else {
        return;
    };
    if modal_backdrop(ctx, p, "confirm_delete_scrim", true) {
        app.confirm_delete = None;
        return;
    }
    let size = clamped_modal_size(ctx, egui::vec2(440.0, 180.0), 280.0, 140.0);
    egui::Window::new("Confirm Removal")
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .fixed_size(size)
        .show(ctx, |ui| {
            let msg = match &cd {
                ConfirmDelete::Project { name, .. } => format!(
                    "Stop active services and remove project '{name}' from DevPanel? Your files on disk will not be touched."
                ),
                ConfirmDelete::Service { name, .. } => {
                    format!("Stop and remove service '{name}' from this project configuration?")
                }
            };
            egui::ScrollArea::vertical()
                .id_salt("confirm_delete_scroll")
                .max_height((size.y - 88.0).max(60.0))
                .show(ui, |ui| {
                    ui.label(RichText::new(msg).size(TEXT_BODY).color(p.text_primary));
                });
            ui.add_space(SPACE_XS);
            ui.separator();
            ui.add_space(SPACE_XS);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if danger_button(ui, p, Some(Icon::Trash), "Confirm Remove").clicked() {
                    match cd {
                        ConfirmDelete::Project { id, .. } => {
                            let _ = app
                                .engine
                                .send(EngineCommand::RemoveProject { project_id: id });
                        }
                        ConfirmDelete::Service {
                            project_id,
                            service_id,
                            ..
                        } => {
                            app.workbench_cache.remove(&project_id);
                            app.expo_info_cache.remove(&project_id);
                            let _ = app.engine.send(EngineCommand::DeleteService {
                                project_id,
                                service_id,
                            });
                        }
                    }
                    app.confirm_delete = None;
                }
                if secondary_button(ui, p, None, "Cancel").clicked() {
                    app.confirm_delete = None;
                }
            });
        });
}

fn render_group_modal(app: &mut DevPanelApp, ctx: &egui::Context, p: &Palette) {
    if !app.group_modal_open {
        return;
    }
    if modal_backdrop(ctx, p, "group_scrim", true) {
        app.new_group_name.clear();
        app.group_modal_open = false;
        return;
    }
    let size = clamped_modal_size(ctx, egui::vec2(400.0, 165.0), 280.0, 140.0);
    egui::Window::new("Create Project Group")
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .fixed_size(size)
        .show(ctx, |ui| {
            ui.label(
                RichText::new("Group Name")
                    .size(TEXT_META)
                    .color(p.text_secondary),
            );
            let te = ui.add(
                egui::TextEdit::singleline(&mut app.new_group_name).desired_width(f32::INFINITY),
            );
            let enter = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(SPACE_SM);
            ui.separator();
            ui.add_space(SPACE_XS);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let can_save = !app.new_group_name.trim().is_empty();
                let mut clicked = false;
                ui.add_enabled_ui(can_save, |ui| {
                    clicked = primary_button(ui, p, Some(Icon::Plus), "Create Group").clicked();
                });
                if (clicked || enter) && can_save {
                    let _ = app.engine.send(EngineCommand::SaveGroup {
                        group: ProjectGroup {
                            id: format!("grp-{}", Uuid::new_v4().simple()),
                            name: app.new_group_name.trim().to_string(),
                            color: None,
                            collapsed: false,
                        },
                    });
                    app.new_group_name.clear();
                    app.group_modal_open = false;
                }
                if secondary_button(ui, p, None, "Cancel").clicked() {
                    app.new_group_name.clear();
                    app.group_modal_open = false;
                }
            });
        });
}

fn render_profile_modal(app: &mut DevPanelApp, ctx: &egui::Context, p: &Palette) {
    if !app.profile_modal_open {
        return;
    }
    if modal_backdrop(ctx, p, "profile_scrim", true) {
        app.new_profile_service_filter.clear();
        app.profile_modal_open = false;
        return;
    }
    let size = clamped_modal_size(ctx, egui::vec2(460.0, 390.0), 300.0, 260.0);
    let body_max_h = (size.y - 96.0).max(120.0);
    egui::Window::new("Create Start Profile")
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .fixed_size(size)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label(
                RichText::new("Profile Name")
                    .size(TEXT_META)
                    .color(p.text_secondary),
            );
            ui.add(
                egui::TextEdit::singleline(&mut app.new_profile_name).desired_width(f32::INFINITY),
            );
            ui.label(
                RichText::new("Description (optional)")
                    .size(TEXT_META)
                    .color(p.text_secondary),
            );
            ui.add(
                egui::TextEdit::singleline(&mut app.new_profile_desc).desired_width(f32::INFINITY),
            );
            ui.label(
                RichText::new("Services included")
                    .size(TEXT_META)
                    .color(p.text_secondary),
            );
            search_field(
                ui,
                p,
                &mut app.new_profile_service_filter,
                "Filter services (optional)…",
                ui.available_width(),
            );
            let q = app.new_profile_service_filter.to_lowercase();
            egui::ScrollArea::vertical()
                .id_salt("profile_services_scroll")
                .max_height((body_max_h - 140.0).max(90.0))
                .show(ui, |ui| {
                    if let Some(ref snap) = app.snap {
                        for pr in &snap.projects {
                            for s in &pr.services {
                                let label = format!("{} ({})", s.name, pr.name);
                                if !q.is_empty() && !label.to_lowercase().contains(&q) {
                                    continue;
                                }
                                let mut sel = app.new_profile_services.contains(&s.id);
                                if ui.checkbox(&mut sel, label).changed() {
                                    if sel {
                                        app.new_profile_services.insert(s.id.clone());
                                    } else {
                                        app.new_profile_services.remove(&s.id);
                                    }
                                }
                            }
                        }
                    }
                });
            ui.add_space(SPACE_XS);
            ui.separator();
            ui.add_space(SPACE_XS);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!app.new_profile_name.trim().is_empty(), |ui| {
                    if primary_button(ui, p, Some(Icon::Check), "Save Profile").clicked() {
                        let _ = app.engine.send(EngineCommand::SaveProfile {
                            profile: StartProfile {
                                id: format!("prof-{}", Uuid::new_v4().simple()),
                                name: app.new_profile_name.trim().to_string(),
                                description: (!app.new_profile_desc.trim().is_empty())
                                    .then(|| app.new_profile_desc.trim().to_string()),
                                service_ids: app.new_profile_services.iter().cloned().collect(),
                                system_service_ids: Vec::new(),
                                is_template: false,
                            },
                        });
                        app.new_profile_name.clear();
                        app.new_profile_desc.clear();
                        app.new_profile_services.clear();
                        app.new_profile_service_filter.clear();
                        app.profile_modal_open = false;
                    }
                });
                if secondary_button(ui, p, None, "Cancel").clicked() {
                    app.new_profile_service_filter.clear();
                    app.profile_modal_open = false;
                }
            });
        });
}

/// Tokenizes CLI arguments honoring single/double quotes and backslash escapes.
fn split_cli_args(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut has_token = false;
    for ch in raw.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            has_token = true;
            continue;
        }
        match ch {
            '\\' if !in_single => {
                escaped = true;
                has_token = true;
            }
            '\'' if !in_double => {
                in_single = !in_single;
                has_token = true;
            }
            '"' if !in_single => {
                in_double = !in_double;
                has_token = true;
            }
            c if c.is_whitespace() && !in_single && !in_double => {
                if has_token {
                    out.push(std::mem::take(&mut cur));
                    has_token = false;
                }
            }
            c => {
                cur.push(c);
                has_token = true;
            }
        }
    }
    if has_token {
        out.push(cur);
    }
    out
}
