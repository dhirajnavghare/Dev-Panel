use crate::app::{ConfirmDelete, DevPanelApp, NavView, ProbeKindChoice};
use crate::theme::Palette;
use devpanel_core::models::{
    ApprovalRecord, CommandSource, CustomAction, ProjectGroup, ReadinessProbe, ServiceConfig,
    ServiceLanConfig, StartProfile, SystemServiceDef,
};
use devpanel_core::runtime::EngineCommand;
use devpanel_core::system::ConflictResolution;
use egui::{Color32, RichText, Stroke};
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
    render_group_modal(app, ctx);
    render_profile_modal(app, ctx);
}

fn render_command_palette(app: &mut DevPanelApp, ctx: &egui::Context, p: &Palette) {
    if !app.cmd_palette_open {
        return;
    }
    let mut open = true;
    egui::Window::new("Command Palette")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 90.0))
        .fixed_size(egui::vec2(520.0, 340.0))
        .show(ctx, |ui| {
            let te = ui.add(
                egui::TextEdit::singleline(&mut app.cmd_palette_query)
                    .hint_text("Type a project, service, profile, or command…")
                    .desired_width(f32::INFINITY),
            );
            te.request_focus();
            ui.separator();

            let q = app.cmd_palette_query.to_lowercase();
            let mut close = false;
            egui::ScrollArea::vertical().show(ui, |ui| {
                // Navigation entries
                for (lbl, view) in [
                    ("Go to Projects", NavView::Projects),
                    ("Go to System Services & Docker", NavView::SystemServices),
                    ("Go to Ports & Conflicts", NavView::Ports),
                    ("Go to History Discovery", NavView::History),
                    ("Go to Merged Logs", NavView::Logs),
                    ("Go to Runtimes & Env", NavView::Runtimes),
                    ("Go to MCP & Security", NavView::McpSecurity),
                    ("Go to Settings", NavView::Settings),
                ] {
                    if (q.is_empty() || lbl.to_lowercase().contains(&q))
                        && ui.selectable_label(false, lbl).clicked()
                    {
                        app.active_view = view;
                        close = true;
                    }
                }
                if (q.is_empty() || "add project folder".contains(&q))
                    && ui
                        .selectable_label(false, "Action: Add Project Folder…")
                        .clicked()
                {
                    app.open_folder_picker_add_project();
                    close = true;
                }
                if (q.is_empty() || "start all".contains(&q))
                    && ui
                        .selectable_label(false, "Action: Start All Services")
                        .clicked()
                {
                    let _ = app.engine.send(EngineCommand::StartAll);
                    close = true;
                }
                if (q.is_empty() || "stop all".contains(&q))
                    && ui
                        .selectable_label(false, "Action: Stop All Services")
                        .clicked()
                {
                    let _ = app.engine.send(EngineCommand::StopAll);
                    close = true;
                }
                if (q.is_empty() || "refresh environment runtimes".contains(&q))
                    && ui
                        .selectable_label(false, "Action: Refresh Login Shell & Runtimes")
                        .clicked()
                {
                    let _ = app.engine.send(EngineCommand::RefreshRuntimesAndEnv);
                    close = true;
                }

                if let Some(snap) = app.snap.clone() {
                    for prof in &snap.profiles {
                        let lbl = format!("Profile: Launch {}", prof.name);
                        if (q.is_empty() || lbl.to_lowercase().contains(&q))
                            && ui
                                .selectable_label(false, RichText::new(lbl).color(p.accent))
                                .clicked()
                        {
                            let _ = app.engine.send(EngineCommand::StartProfile {
                                profile_id: prof.id.clone(),
                            });
                            close = true;
                        }
                    }
                    for pr in &snap.projects {
                        for s in &pr.services {
                            let start_lbl = format!("Start: {} ({})", s.name, pr.name);
                            if (q.is_empty() || start_lbl.to_lowercase().contains(&q))
                                && ui.selectable_label(false, start_lbl).clicked()
                            {
                                let _ = app.engine.send(EngineCommand::StartService {
                                    service_id: s.id.clone(),
                                });
                                close = true;
                            }
                            let stop_lbl = format!("Stop: {} ({})", s.name, pr.name);
                            if !q.is_empty()
                                && stop_lbl.to_lowercase().contains(&q)
                                && ui.selectable_label(false, stop_lbl).clicked()
                            {
                                let _ = app.engine.send(EngineCommand::StopService {
                                    service_id: s.id.clone(),
                                });
                                close = true;
                            }
                        }
                    }
                }
            });
            if close {
                app.cmd_palette_open = false;
            }
        });
    if !open {
        app.cmd_palette_open = false;
    }
}

fn render_quit_modal(app: &mut DevPanelApp, ctx: &egui::Context, p: &Palette) {
    if !app.quit_modal_open {
        return;
    }
    let (running, _) = app.running_service_count();
    egui::Window::new("Quit DevPanel")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .fixed_size(egui::vec2(420.0, 170.0))
        .show(ctx, |ui| {
            ui.label(
                RichText::new(format!(
                    "{running} managed service(s) are currently active. Choose how DevPanel should exit:"
                ))
                .color(p.text_primary),
            );
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui
                    .button(RichText::new("Stop All & Quit").strong().color(p.err))
                    .clicked()
                {
                    let _ = app.engine.send(EngineCommand::QuitStopAll);
                    app.quit_modal_open = false;
                }
                if ui.button("Detach & Keep Running").clicked() {
                    let _ = app.engine.send(EngineCommand::QuitDetach);
                    app.quit_modal_open = false;
                }
                if ui.button("Cancel").clicked() {
                    app.quit_modal_open = false;
                }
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

    egui::Window::new(if ed.is_new {
        "Add Service"
    } else {
        "Edit Service"
    })
    .open(&mut keep_open)
    .collapsible(false)
    .resizable(true)
    .default_size(egui::vec2(520.0, 500.0))
    .show(ctx, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.label("Service Name");
            ui.text_edit_singleline(&mut ed.name);
            ui.label("Executable Command");
            ui.text_edit_singleline(&mut ed.command);
            ui.label("Arguments (space-separated)");
            ui.text_edit_singleline(&mut ed.args_text);
            ui.checkbox(
                &mut ed.use_shell,
                "Execute via /bin/sh -c (explicit approval required)",
            );
            ui.label("Working Directory");
            ui.text_edit_singleline(&mut ed.cwd);
            ui.horizontal(|ui| {
                ui.label("Port:");
                ui.add(egui::TextEdit::singleline(&mut ed.port_text).desired_width(80.0));
                ui.label("URL:");
                ui.text_edit_singleline(&mut ed.url);
            });
            ui.label(".env File Path (relative or absolute)");
            ui.text_edit_singleline(&mut ed.env_file);
            ui.label("Extra Environment Variables (KEY=VALUE per line)");
            ui.add(egui::TextEdit::multiline(&mut ed.env_text).desired_rows(3));

            ui.separator();
            ui.label("Readiness Probe");
            ui.horizontal(|ui| {
                ui.selectable_value(&mut ed.probe_kind, ProbeKindChoice::None, "None");
                ui.selectable_value(&mut ed.probe_kind, ProbeKindChoice::Tcp, "TCP");
                ui.selectable_value(&mut ed.probe_kind, ProbeKindChoice::Http, "HTTP");
            });
            if ed.probe_kind != ProbeKindChoice::None {
                ui.add(egui::TextEdit::singleline(&mut ed.probe_target).hint_text(
                    if ed.probe_kind == ProbeKindChoice::Tcp {
                        "127.0.0.1:8080"
                    } else {
                        "http://127.0.0.1:8080/health"
                    },
                ));
            }

            ui.separator();
            ui.label("Dependencies (started & probed first)");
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

            ui.checkbox(
                &mut ed.approve_on_save,
                RichText::new("Approve this exact command for execution").color(p.warn),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Save").strong()).clicked() {
                    let mut env = BTreeMap::new();
                    for line in ed.env_text.lines() {
                        if let Some((k, v)) = line.split_once('=') {
                            let key = k.trim();
                            if !key.is_empty() {
                                env.insert(key.to_string(), v.trim().to_string());
                            }
                        }
                    }
                    let port = ed.port_text.trim().parse::<u16>().ok().filter(|&v| v > 0);
                    let probe = match ed.probe_kind {
                        ProbeKindChoice::None => None,
                        ProbeKindChoice::Tcp => {
                            let (h, prt) = ed
                                .probe_target
                                .rsplit_once(':')
                                .unwrap_or(("127.0.0.1", ed.probe_target.as_str()));
                            prt.parse::<u16>().ok().map(|pnum| ReadinessProbe::Tcp {
                                host: h.trim().to_string(),
                                port: pnum,
                                timeout_ms: 1_500,
                                interval_ms: 500,
                                max_wait_ms: 20_000,
                            })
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
                    let mut svc = ServiceConfig {
                        id: ed.service_id.clone(),
                        project_id: ed.project_id.clone(),
                        name: ed.name.trim().to_string(),
                        stack: None,
                        command: ed.command.trim().to_string(),
                        args: ed
                            .args_text
                            .split_whitespace()
                            .map(str::to_string)
                            .collect(),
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
                        lan_config: ServiceLanConfig::default(),
                        source: ed.source,
                        approval: ApprovalRecord::default(),
                        auto_open_browser: false,
                        color_hint: None,
                    };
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
                if ui.button("Cancel").clicked() {
                    app.service_editor = None;
                }
            });
        });
    });

    if keep_open && app.service_editor.is_some() {
        app.service_editor = Some(ed);
    } else {
        app.service_editor = None;
    }
}

fn render_action_editor(app: &mut DevPanelApp, ctx: &egui::Context, _p: &Palette) {
    let Some(mut ed) = app.action_editor.clone() else {
        return;
    };
    let mut keep_open = true;
    egui::Window::new("Add Custom Action")
        .open(&mut keep_open)
        .collapsible(false)
        .fixed_size(egui::vec2(440.0, 280.0))
        .show(ctx, |ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut ed.name);
            ui.label("Description");
            ui.text_edit_singleline(&mut ed.description);
            ui.label("Command");
            ui.text_edit_singleline(&mut ed.command);
            ui.label("Arguments (space-separated)");
            ui.text_edit_singleline(&mut ed.args_text);
            ui.checkbox(&mut ed.use_shell, "Run via /bin/sh -c");
            ui.checkbox(&mut ed.approve_on_save, "Approve on save");
            ui.horizontal(|ui| {
                if ui.button("Save Action").clicked()
                    && !ed.name.trim().is_empty()
                    && !ed.command.trim().is_empty()
                {
                    let act = CustomAction {
                        id: ed.id.clone(),
                        name: ed.name.trim().to_string(),
                        description: Some(ed.description.trim().to_string()),
                        command: ed.command.trim().to_string(),
                        args: ed
                            .args_text
                            .split_whitespace()
                            .map(str::to_string)
                            .collect(),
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
                if ui.button("Cancel").clicked() {
                    app.action_editor = None;
                }
            });
        });
    if keep_open && app.action_editor.is_some() {
        app.action_editor = Some(ed);
    } else {
        app.action_editor = None;
    }
}

fn render_sys_service_editor(app: &mut DevPanelApp, ctx: &egui::Context, _p: &Palette) {
    let Some(mut ed) = app.sys_service_editor.clone() else {
        return;
    };
    let mut keep_open = true;
    egui::Window::new("Add User-Defined System Service")
        .open(&mut keep_open)
        .collapsible(false)
        .fixed_size(egui::vec2(460.0, 320.0))
        .show(ctx, |ui| {
            ui.label("Display Name");
            ui.text_edit_singleline(&mut ed.name);
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut ed.kind,
                    devpanel_core::models::SystemServiceKind::LaunchAgent,
                    "LaunchAgent",
                );
                ui.selectable_value(
                    &mut ed.kind,
                    devpanel_core::models::SystemServiceKind::Homebrew,
                    "Homebrew",
                );
                ui.selectable_value(
                    &mut ed.kind,
                    devpanel_core::models::SystemServiceKind::ExternalProbe,
                    "External Probe",
                );
            });
            ui.label("LaunchAgent Label (optional)");
            ui.text_edit_singleline(&mut ed.launchd_label);
            ui.label("Homebrew Formula (optional)");
            ui.text_edit_singleline(&mut ed.brew_formula);
            ui.label("Plist Path (optional)");
            ui.text_edit_singleline(&mut ed.plist_path);
            ui.horizontal(|ui| {
                ui.label("Port:");
                ui.add(egui::TextEdit::singleline(&mut ed.port_text).desired_width(80.0));
                ui.label("HTTP Probe URL:");
                ui.text_edit_singleline(&mut ed.probe_url);
            });
            ui.horizontal(|ui| {
                if ui.button("Save Service").clicked() && !ed.name.trim().is_empty() {
                    let port = ed.port_text.trim().parse::<u16>().ok().filter(|&v| v > 0);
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
                if ui.button("Cancel").clicked() {
                    app.sys_service_editor = None;
                }
            });
        });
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
    let mut keep_open = true;
    egui::Window::new(format!("LAN QR — {}", lm.service_name))
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .fixed_size(egui::vec2(380.0, 390.0))
        .show(ctx, |ui| {
            if let Some(ref qr) = lm.qr {
                ui.vertical_centered(|ui| {
                    let module_px = (220.0 / qr.size as f32).clamp(3.0, 10.0);
                    let quiet = 4;
                    let total_px = (qr.size + quiet * 2) as f32 * module_px;
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(total_px, total_px), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 6.0, Color32::WHITE);
                    for y in 0..qr.size {
                        for x in 0..qr.size {
                            if qr.is_dark(x, y) {
                                let cell = egui::Rect::from_min_size(
                                    rect.min + egui::vec2((x + quiet) as f32 * module_px, (y + quiet) as f32 * module_px),
                                    egui::vec2(module_px, module_px),
                                );
                                ui.painter().rect_filled(cell, 0.0, Color32::BLACK);
                            }
                        }
                    }
                    ui.add_space(8.0);
                    ui.label(RichText::new(&qr.payload).monospace().strong());
                    ui.horizontal(|ui| {
                        if ui.button("Copy URL").clicked() {
                            ui.ctx().copy_text(qr.payload.clone());
                            app.push_toast("Copied LAN URL.", false);
                        }
                        if ui.button(RichText::new("Restore Localhost").color(p.ok).strong()).clicked() {
                            let _ = app.engine.send(EngineCommand::RestoreLocalhostForService {
                                service_id: lm.service_id.clone(),
                            });
                            app.lan_modal = None;
                        }
                    });
                });
            } else {
                ui.label(
                    RichText::new("Security Confirmation Required")
                        .strong()
                        .color(p.warn),
                );
                ui.add_space(6.0);
                ui.label(format!(
                    "Exposing '{}' will bind it to 0.0.0.0:{} and make it reachable from other devices on your local network ({}).",
                    lm.service_name, lm.port, lm.lan_ip
                ));
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Localhost binding is restored automatically when the service stops or when you click 'Restore Localhost'.",
                    )
                    .size(12.0)
                    .color(p.text_muted),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new("Confirm & Expose on LAN").strong().color(p.warn))
                        .clicked()
                    {
                        let _ = app.engine.send(EngineCommand::EnableLanForService {
                            service_id: lm.service_id.clone(),
                            confirmed: true,
                        });
                    }
                    if ui.button("Cancel").clicked() {
                        app.lan_modal = None;
                    }
                });
            }
        });
    if !keep_open {
        app.lan_modal = None;
    } else if app.lan_modal.is_some() {
        // Preserve any freshly received `active_plan` / `qr` from drain_events.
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
    let mut keep_open = true;
    egui::Window::new(format!("Resolve Port {} Conflict", cm.listener.port))
        .open(&mut keep_open)
        .collapsible(false)
        .fixed_size(egui::vec2(460.0, 220.0))
        .show(ctx, |ui| {
            ui.label(format!(
                "Port {} is currently held by '{}' (PID {}).",
                cm.listener.port, cm.listener.process_name, cm.listener.pid
            ));
            if let (Some(sid), Some(sug)) = (cm.conflicting_service_id.clone(), cm.suggested_port) {
                ui.add_space(8.0);
                if ui.button(format!("Switch DevPanel service to free port {sug} (Recommended)")).clicked() {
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
            ui.add_space(8.0);
            if cm.listener.is_owned_by_current_user {
                if let Some(ident) = cm.listener.identity {
                    ui.checkbox(&mut cm.confirmed_stop, "Confirm sending SIGTERM to this user-owned process");
                    if ui
                        .add_enabled(
                            cm.confirmed_stop,
                            egui::Button::new(RichText::new("Stop Conflicting Process").color(p.err)),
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
                }
            } else {
                ui.label(
                    RichText::new("This process belongs to another user/system account. DevPanel will never use sudo to kill it.")
                        .color(p.warn)
                        .size(12.0),
                );
            }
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
    egui::Window::new("Confirm Removal")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            let msg = match &cd {
                ConfirmDelete::Project { name, .. } => {
                    format!("Stop active services and remove project '{name}' from DevPanel? (Files on disk are untouched.)")
                }
                ConfirmDelete::Service { name, .. } => {
                    format!("Stop and delete service '{name}' from project configuration?")
                }
            };
            ui.label(msg);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Confirm Remove").color(p.err).strong()).clicked() {
                    match cd {
                        ConfirmDelete::Project { id, .. } => {
                            let _ = app.engine.send(EngineCommand::RemoveProject { project_id: id });
                        }
                        ConfirmDelete::Service {
                            project_id,
                            service_id,
                            ..
                        } => {
                            let _ = app.engine.send(EngineCommand::DeleteService {
                                project_id,
                                service_id,
                            });
                        }
                    }
                    app.confirm_delete = None;
                }
                if ui.button("Cancel").clicked() {
                    app.confirm_delete = None;
                }
            });
        });
}

fn render_group_modal(app: &mut DevPanelApp, ctx: &egui::Context) {
    if !app.group_modal_open {
        return;
    }
    egui::Window::new("Create Project Group")
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.label("Group Name");
            ui.text_edit_singleline(&mut app.new_group_name);
            ui.horizontal(|ui| {
                if ui.button("Create").clicked() && !app.new_group_name.trim().is_empty() {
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
                if ui.button("Cancel").clicked() {
                    app.group_modal_open = false;
                }
            });
        });
}

fn render_profile_modal(app: &mut DevPanelApp, ctx: &egui::Context) {
    if !app.profile_modal_open {
        return;
    }
    egui::Window::new("Create Start Profile")
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.label("Profile Name");
            ui.text_edit_singleline(&mut app.new_profile_name);
            ui.label("Description");
            ui.text_edit_singleline(&mut app.new_profile_desc);
            ui.label("Services included:");
            if let Some(ref snap) = app.snap {
                for pr in &snap.projects {
                    for s in &pr.services {
                        let mut sel = app.new_profile_services.contains(&s.id);
                        if ui
                            .checkbox(&mut sel, format!("{} ({})", s.name, pr.name))
                            .changed()
                        {
                            if sel {
                                app.new_profile_services.insert(s.id.clone());
                            } else {
                                app.new_profile_services.remove(&s.id);
                            }
                        }
                    }
                }
            }
            ui.horizontal(|ui| {
                if ui.button("Save Profile").clicked() && !app.new_profile_name.trim().is_empty() {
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
                    app.profile_modal_open = false;
                }
                if ui.button("Cancel").clicked() {
                    app.profile_modal_open = false;
                }
            });
        });
}

#[allow(dead_code)]
fn _keep_stroke() -> Stroke {
    Stroke::NONE
}
