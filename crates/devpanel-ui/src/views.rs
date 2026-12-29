use crate::app::{
    ActionEditorState, ConfirmDelete, ConflictModalState, DevPanelApp, DrawerTab, LanConfirmState,
    ProbeKindChoice, ServiceEditorState, SystemServiceEditorState, render_metric_text,
};
use crate::theme::{Palette, card_frame, pill_badge, spans_to_layout_job, status_dot};
use devpanel_core::history::ConfidenceClass;
use devpanel_core::models::{
    CommandSource, LogStream, ReadinessProbe, RestartPolicy, ServiceRuntimeStatus,
    SystemServiceKind, ThemeMode,
};
use devpanel_core::runtime::EngineCommand;
use egui::RichText;
use std::collections::BTreeSet;
use uuid::Uuid;

pub fn render_projects_view(app: &mut DevPanelApp, ui: &mut egui::Ui, p: &Palette) {
    let Some(snap) = app.snap.clone() else {
        ui.label(RichText::new("Initializing DevPanel background runtime…").color(p.text_muted));
        return;
    };

    if !snap.config_notices.is_empty() {
        for notice in &snap.config_notices {
            card_frame(p).show(ui, |ui| {
                ui.horizontal(|ui| {
                    pill_badge(ui, "Config Notice", p.warn);
                    ui.label(
                        RichText::new(&notice.message)
                            .color(p.text_secondary)
                            .size(12.0),
                    );
                });
            });
            ui.add_space(6.0);
        }
    }

    if snap.projects.is_empty() {
        card_frame(p).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(28.0);
                ui.label(
                    RichText::new("Welcome to DevPanel")
                        .size(22.0)
                        .strong()
                        .color(p.text_primary),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Manage local Java, Node.js, PHP, Rust, and Docker Compose services without typing terminal commands.",
                    )
                    .color(p.text_secondary),
                );
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new("Add Project Folder").strong())
                        .clicked()
                    {
                        app.open_folder_picker_add_project();
                    }
                    if ui.button("Scan Workspace Folder").clicked() {
                        app.active_view = crate::app::NavView::History;
                        app.open_folder_picker_scan();
                    }
                    if ui.button("Opt-In History Discovery").clicked() {
                        app.active_view = crate::app::NavView::History;
                    }
                });
                ui.add_space(28.0);
            });
        });
        return;
    }

    let Some(project) = app.current_project().cloned() else {
        return;
    };

    // --- Project Header Card ---
    card_frame(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&project.name)
                            .size(19.0)
                            .strong()
                            .color(p.text_primary),
                    );
                    for stack in &project.detected_stacks {
                        pill_badge(ui, stack.display_name(), p.accent);
                    }
                });
                ui.label(
                    RichText::new(project.root_path.to_string_lossy().as_ref())
                        .monospace()
                        .size(11.5)
                        .color(p.text_muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Remove").clicked() {
                    app.confirm_delete = Some(ConfirmDelete::Project {
                        id: project.id.clone(),
                        name: project.name.clone(),
                    });
                }
                if ui.button("Stop All").clicked() {
                    let _ = app.engine.send(EngineCommand::StopAllProject {
                        project_id: project.id.clone(),
                    });
                }
                if ui.button(RichText::new("Start All").strong()).clicked() {
                    let _ = app.engine.send(EngineCommand::StartAllProject {
                        project_id: project.id.clone(),
                    });
                }
                if ui.button("Open Folder").clicked() {
                    let _ = open::that(&project.root_path);
                }
                if ui.button("+ Service").clicked() {
                    app.service_editor = Some(ServiceEditorState {
                        is_new: true,
                        project_id: project.id.clone(),
                        service_id: format!("svc-{}", Uuid::new_v4().simple()),
                        name: String::new(),
                        command: String::new(),
                        args_text: String::new(),
                        use_shell: false,
                        cwd: project.root_path.to_string_lossy().into_owned(),
                        port_text: String::new(),
                        url: String::new(),
                        env_text: String::new(),
                        env_file: ".env".into(),
                        depends_on: BTreeSet::new(),
                        probe_kind: ProbeKindChoice::None,
                        probe_target: String::new(),
                        restart_policy: RestartPolicy::Disabled,
                        approve_on_save: true,
                        source: CommandSource::UserCreated,
                    });
                }
            });
        });

        ui.add_space(8.0);
        // Runtime version controls + group selector
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Node:").size(12.0).color(p.text_secondary));
            let cur_node = project
                .runtime
                .node_version
                .clone()
                .unwrap_or_else(|| "System Default".into());
            egui::ComboBox::from_id_salt("proj_node_rt")
                .selected_text(&cur_node)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(project.runtime.node_version.is_none(), "System Default")
                        .clicked()
                    {
                        let mut updated = project.clone();
                        updated.runtime.node_version = None;
                        let _ = app
                            .engine
                            .send(EngineCommand::UpdateProject { project: updated });
                    }
                    for inst in &snap.runtimes.node {
                        let sel = project.runtime.node_version.as_deref() == Some(inst.id.as_str())
                            || project.runtime.node_version.as_deref()
                                == Some(inst.version.as_str());
                        if ui.selectable_label(sel, &inst.label).clicked() {
                            let mut updated = project.clone();
                            updated.runtime.node_version = Some(inst.id.clone());
                            let _ = app
                                .engine
                                .send(EngineCommand::UpdateProject { project: updated });
                        }
                    }
                });

            ui.label(RichText::new("Java:").size(12.0).color(p.text_secondary));
            let cur_java = project
                .runtime
                .java_version
                .clone()
                .unwrap_or_else(|| "System Default".into());
            egui::ComboBox::from_id_salt("proj_java_rt")
                .selected_text(&cur_java)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(project.runtime.java_version.is_none(), "System Default")
                        .clicked()
                    {
                        let mut updated = project.clone();
                        updated.runtime.java_version = None;
                        let _ = app
                            .engine
                            .send(EngineCommand::UpdateProject { project: updated });
                    }
                    for inst in &snap.runtimes.java {
                        let sel = project.runtime.java_version.as_deref() == Some(inst.id.as_str())
                            || project.runtime.java_version.as_deref()
                                == Some(inst.version.as_str());
                        if ui.selectable_label(sel, &inst.label).clicked() {
                            let mut updated = project.clone();
                            updated.runtime.java_version = Some(inst.id.clone());
                            let _ = app
                                .engine
                                .send(EngineCommand::UpdateProject { project: updated });
                        }
                    }
                });

            if ui.small_button("↻ Refresh Env").clicked() {
                let _ = app.engine.send(EngineCommand::RefreshRuntimesAndEnv);
            }

            ui.separator();
            ui.label(RichText::new("Group:").size(12.0).color(p.text_secondary));
            let cur_grp = project
                .group_id
                .as_ref()
                .and_then(|gid| snap.groups.iter().find(|g| &g.id == gid))
                .map(|g| g.name.as_str())
                .unwrap_or("None");
            egui::ComboBox::from_id_salt("proj_group_sel")
                .selected_text(cur_grp)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(project.group_id.is_none(), "None")
                        .clicked()
                    {
                        let _ = app.engine.send(EngineCommand::AssignProjectGroup {
                            project_id: project.id.clone(),
                            group_id: None,
                        });
                    }
                    for grp in &snap.groups {
                        let sel = project.group_id.as_deref() == Some(grp.id.as_str());
                        if ui.selectable_label(sel, &grp.name).clicked() {
                            let _ = app.engine.send(EngineCommand::AssignProjectGroup {
                                project_id: project.id.clone(),
                                group_id: Some(grp.id.clone()),
                            });
                        }
                    }
                });
        });
    });

    ui.add_space(10.0);
    ui.label(
        RichText::new(format!("SERVICES ({})", project.services.len()))
            .size(11.0)
            .strong()
            .color(p.text_muted),
    );
    ui.add_space(4.0);

    // --- Services List ---
    for svc in &project.services {
        let st = snap
            .statuses
            .get(&svc.id)
            .cloned()
            .unwrap_or_else(|| ServiceRuntimeStatus::stopped(&svc.id));
        let st_color = p.lifecycle_color(&st.lifecycle);
        let unapproved = !svc.approval.approved;

        card_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                status_dot(ui, st_color, 10.0);
                ui.label(
                    RichText::new(&svc.name)
                        .size(14.5)
                        .strong()
                        .color(p.text_primary),
                );
                pill_badge(ui, st.lifecycle.display_label(), st_color);
                if unapproved {
                    pill_badge(ui, "Review Required", p.warn);
                }
                if let Some(port) = svc.port {
                    pill_badge(ui, &format!(":{port}"), p.info);
                }
                if st.lan_active {
                    pill_badge(ui, "LAN Exposed", p.warn);
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Delete").clicked() {
                        app.confirm_delete = Some(ConfirmDelete::Service {
                            project_id: project.id.clone(),
                            service_id: svc.id.clone(),
                            name: svc.name.clone(),
                        });
                    }
                    if ui.small_button("Edit").clicked() {
                        let env_text = svc
                            .env
                            .iter()
                            .map(|(k, v)| format!("{k}={v}"))
                            .collect::<Vec<_>>()
                            .join("\n");
                        let (probe_kind, probe_target) = match &svc.readiness_probe {
                            Some(ReadinessProbe::Tcp { host, port, .. }) => {
                                (ProbeKindChoice::Tcp, format!("{host}:{port}"))
                            }
                            Some(ReadinessProbe::Http { url, .. }) => {
                                (ProbeKindChoice::Http, url.clone())
                            }
                            None => (ProbeKindChoice::None, String::new()),
                        };
                        app.service_editor = Some(ServiceEditorState {
                            is_new: false,
                            project_id: project.id.clone(),
                            service_id: svc.id.clone(),
                            name: svc.name.clone(),
                            command: svc.command.clone(),
                            args_text: svc.args.join(" "),
                            use_shell: svc.use_shell,
                            cwd: svc.cwd.to_string_lossy().into_owned(),
                            port_text: svc.port.map(|v| v.to_string()).unwrap_or_default(),
                            url: svc.url.clone().unwrap_or_default(),
                            env_text,
                            env_file: svc
                                .env_file
                                .as_ref()
                                .map(|f| f.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                            depends_on: svc.depends_on.iter().cloned().collect(),
                            probe_kind,
                            probe_target,
                            restart_policy: svc.restart_policy.unwrap_or(RestartPolicy::Disabled),
                            approve_on_save: svc.approval.approved,
                            source: svc.source,
                        });
                    }
                    if ui.small_button("Logs").clicked() {
                        app.drawer_open = true;
                        app.drawer_tab = DrawerTab::ServiceLogs;
                        app.drawer_service_id = Some(svc.id.clone());
                    }
                    if let Some(port) = svc.port {
                        if st.lan_active {
                            if ui.small_button("Restore Localhost").clicked() {
                                let _ =
                                    app.engine.send(EngineCommand::RestoreLocalhostForService {
                                        service_id: svc.id.clone(),
                                    });
                            }
                        } else if ui.small_button("LAN QR").clicked() {
                            app.lan_modal = Some(LanConfirmState {
                                service_id: svc.id.clone(),
                                service_name: svc.name.clone(),
                                port,
                                lan_ip: snap.lan_ip.clone().unwrap_or_else(|| "unavailable".into()),
                                active_plan: None,
                                qr: None,
                            });
                        }
                    }
                    if let Some(url) = st.active_url.clone().or_else(|| svc.browser_url())
                        && ui.small_button("Open").on_hover_text(&url).clicked()
                    {
                        let _ = open::that(&url);
                    }
                    if st.lifecycle.is_active() {
                        if ui.small_button("Restart").clicked() {
                            let _ = app.engine.send(EngineCommand::RestartService {
                                service_id: svc.id.clone(),
                            });
                        }
                        if ui.small_button("Stop").clicked() {
                            let _ = app.engine.send(EngineCommand::StopService {
                                service_id: svc.id.clone(),
                            });
                        }
                    } else if unapproved {
                        if ui
                            .button(RichText::new("Approve Command").color(p.warn).strong())
                            .clicked()
                        {
                            let _ = app.engine.send(EngineCommand::ApproveService {
                                service_id: svc.id.clone(),
                            });
                        }
                    } else if ui.button(RichText::new("Start").strong()).clicked() {
                        let _ = app.engine.send(EngineCommand::StartService {
                            service_id: svc.id.clone(),
                        });
                    }
                });
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(svc.display_command())
                        .monospace()
                        .size(11.5)
                        .color(p.text_secondary),
                );
                if let Some(ident) = st.identity {
                    ui.label(
                        RichText::new(format!(
                            "• PID {} • {}",
                            ident.pid,
                            render_metric_text(st.cpu_percent, st.rss_bytes, st.child_count)
                        ))
                        .size(11.5)
                        .color(p.text_muted),
                    );
                }
                if !svc.depends_on.is_empty() {
                    ui.label(
                        RichText::new(format!("• depends on {} svc(s)", svc.depends_on.len()))
                            .size(11.5)
                            .color(p.text_muted),
                    );
                }
                if let Some(healthy) = st.probe_healthy {
                    pill_badge(
                        ui,
                        if healthy { "Probe OK" } else { "Probe Failing" },
                        if healthy { p.ok } else { p.err },
                    );
                }
            });

            if let Some(ref err) = st.last_error {
                ui.label(RichText::new(err).color(p.err).size(12.0));
            }
            if unapproved {
                ui.label(
                    RichText::new(
                        "Repository-derived command is blocked until you review and approve it.",
                    )
                    .size(11.5)
                    .color(p.warn),
                );
            }
        });
        ui.add_space(6.0);
    }

    // --- Custom Actions Bar ---
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("CUSTOM ACTIONS")
                .size(11.0)
                .strong()
                .color(p.text_muted),
        );
        if ui.small_button("+ Add Action").clicked() {
            app.action_editor = Some(ActionEditorState {
                project_id: project.id.clone(),
                id: format!("act-{}", Uuid::new_v4().simple()),
                name: String::new(),
                description: String::new(),
                command: String::new(),
                args_text: String::new(),
                use_shell: false,
                approve_on_save: true,
            });
        }
    });
    card_frame(p).show(ui, |ui| {
        if project.custom_actions.is_empty() {
            ui.label(RichText::new("No custom actions configured.").color(p.text_muted));
        } else {
            ui.horizontal_wrapped(|ui| {
                for act in &project.custom_actions {
                    if act.approval.approved {
                        if ui
                            .button(&act.name)
                            .on_hover_text(format!(
                                "{}\n{} {}",
                                act.description.as_deref().unwrap_or(""),
                                act.command,
                                act.args.join(" ")
                            ))
                            .clicked()
                        {
                            let _ = app.engine.send(EngineCommand::RunCustomAction {
                                project_id: project.id.clone(),
                                action_id: act.id.clone(),
                            });
                            app.drawer_open = true;
                            app.drawer_tab = DrawerTab::ActionOutput;
                        }
                    } else if ui
                        .button(RichText::new(format!("Approve: {}", act.name)).color(p.warn))
                        .clicked()
                    {
                        let _ = app.engine.send(EngineCommand::ApproveAction {
                            project_id: project.id.clone(),
                            action_id: act.id.clone(),
                        });
                    }
                }
            });
        }
    });

    // --- Masked .env Inspector ---
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(".ENV VARIABLES (SECRETS MASKED)")
                .size(11.0)
                .strong()
                .color(p.text_muted),
        );
        if ui.small_button("Load / Refresh .env").clicked() {
            let _ = app.engine.send(EngineCommand::LoadEnvViews {
                project_id: project.id.clone(),
            });
        }
    });
    if let Some(entries) = app.env_views.get(&project.id).cloned() {
        card_frame(p).show(ui, |ui| {
            if entries.is_empty() {
                ui.label(RichText::new("No .env files found in project root.").color(p.text_muted));
            } else {
                egui::Grid::new("env_grid")
                    .num_columns(3)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        for entry in &entries {
                            ui.label(RichText::new(&entry.key).monospace().strong().size(11.5));
                            let reveal_id = format!("{}:{}", project.id, entry.key);
                            let revealed = app.revealed_env_keys.contains(&reveal_id);
                            let display = if entry.is_secret && !revealed {
                                &entry.masked_value
                            } else {
                                &entry.raw_value
                            };
                            ui.label(
                                RichText::new(display)
                                    .monospace()
                                    .size(11.5)
                                    .color(p.text_secondary),
                            );
                            if entry.is_secret {
                                if ui
                                    .small_button(if revealed { "Hide" } else { "Reveal" })
                                    .clicked()
                                {
                                    if revealed {
                                        app.revealed_env_keys.remove(&reveal_id);
                                    } else {
                                        app.revealed_env_keys.insert(reveal_id);
                                    }
                                }
                            } else {
                                ui.label("");
                            }
                            ui.end_row();
                        }
                    });
            }
        });
    }
}

pub fn render_system_services_view(app: &mut DevPanelApp, ui: &mut egui::Ui, p: &Palette) {
    let Some(snap) = app.snap.clone() else {
        return;
    };

    // --- Docker Runtime Card ---
    card_frame(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Docker Daemon Status").size(15.0).strong());
            pill_badge(
                ui,
                if snap.docker.any_daemon_ready {
                    "Ready"
                } else {
                    "Unavailable"
                },
                if snap.docker.any_daemon_ready {
                    p.ok
                } else {
                    p.warn
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Re-check Docker").clicked() {
                    let _ = app.engine.send(EngineCommand::RefreshDocker);
                }
            });
        });
        if let Some(ref warn) = snap.docker.summary_warning {
            ui.add_space(4.0);
            ui.label(RichText::new(warn).color(p.warn).size(12.0));
        }
        if let Some(ref ctx_name) = snap.docker.active_context {
            ui.label(
                RichText::new(format!("Active context: {ctx_name}"))
                    .monospace()
                    .size(11.5)
                    .color(p.text_muted),
            );
        }
        ui.add_space(6.0);
        for rt in &snap.docker.runtimes {
            ui.horizontal(|ui| {
                status_dot(
                    ui,
                    if rt.daemon_responding {
                        p.ok
                    } else {
                        p.text_muted
                    },
                    9.0,
                );
                ui.label(RichText::new(&rt.label).strong());
                ui.label(
                    RichText::new(rt.socket_path.to_string_lossy().as_ref())
                        .monospace()
                        .size(11.0)
                        .color(p.text_muted),
                );
                if rt.is_active_context {
                    pill_badge(ui, "Active Context", p.info);
                }
                if let Some(ref rem) = rt.remediation {
                    ui.label(RichText::new(rem).size(11.5).color(p.warn));
                }
            });
        }
    });

    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("HOMEBREW & LAUNCHAGENT SERVICES")
                .size(11.0)
                .strong()
                .color(p.text_muted),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("+ Add System Service").clicked() {
                app.sys_service_editor = Some(SystemServiceEditorState {
                    name: String::new(),
                    kind: SystemServiceKind::LaunchAgent,
                    launchd_label: String::new(),
                    brew_formula: String::new(),
                    plist_path: String::new(),
                    port_text: String::new(),
                    url: String::new(),
                    probe_url: String::new(),
                });
            }
            if ui.small_button("Refresh").clicked() {
                let _ = app.engine.send(EngineCommand::RefreshSystemServices);
            }
        });
    });
    ui.add_space(4.0);

    for svc in &snap.system_services {
        let color = p.sys_state_color(&svc.state);
        card_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                status_dot(ui, color, 10.0);
                ui.label(RichText::new(&svc.def.name).strong().size(14.0));
                pill_badge(ui, svc.state.display_label(), color);
                if let Some(port) = svc.def.port {
                    pill_badge(ui, &format!(":{port}"), p.info);
                }
                if let Some(healthy) = svc.probe_healthy {
                    pill_badge(
                        ui,
                        if healthy { "Probe OK" } else { "Probe Down" },
                        if healthy { p.ok } else { p.err },
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !svc.is_builtin && ui.small_button("Remove").clicked() {
                        let _ = app.engine.send(EngineCommand::RemoveUserSystemService {
                            id: svc.def.id.clone(),
                        });
                    }
                    if let Some(ref url) = svc.def.url
                        && ui.small_button("Open").clicked()
                    {
                        let _ = open::that(url);
                    }
                    if svc.def.kind != SystemServiceKind::ExternalProbe {
                        if ui.small_button("Restart").clicked() {
                            let _ = app.engine.send(EngineCommand::RestartSystemService {
                                id: svc.def.id.clone(),
                            });
                        }
                        if ui.small_button("Stop").clicked() {
                            let _ = app.engine.send(EngineCommand::StopSystemService {
                                id: svc.def.id.clone(),
                            });
                        }
                        if ui.small_button("Start").clicked() {
                            let _ = app.engine.send(EngineCommand::StartSystemService {
                                id: svc.def.id.clone(),
                            });
                        }
                    }
                });
            });
            ui.label(RichText::new(&svc.detail).size(11.5).color(p.text_muted));
            if let Some(ref pd) = svc.probe_detail {
                ui.label(RichText::new(pd).size(11.5).color(p.text_secondary));
            }
        });
        ui.add_space(6.0);
    }
}

pub fn render_ports_view(app: &mut DevPanelApp, ui: &mut egui::Ui, p: &Palette) {
    let Some(snap) = app.snap.clone() else {
        return;
    };

    card_frame(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Check Port Availability:").strong());
            ui.add(egui::TextEdit::singleline(&mut app.port_check_input).desired_width(80.0));
            if ui.button("Check").clicked()
                && let Ok(port) = app.port_check_input.trim().parse::<u16>()
            {
                let _ = app.engine.send(EngineCommand::CheckPort { port });
            }
            if let Some(ref res) = app.port_check_result {
                pill_badge(
                    ui,
                    if res.available { "Available" } else { "In Use" },
                    if res.available { p.ok } else { p.warn },
                );
                if let Some(sug) = res.suggested_free_port {
                    ui.label(
                        RichText::new(format!("Suggested free port: {sug}"))
                            .size(12.0)
                            .color(p.text_secondary),
                    );
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Refresh Ports").clicked() {
                    let _ = app.engine.send(EngineCommand::RefreshPorts);
                }
            });
        });
    });

    ui.add_space(8.0);
    ui.add(
        egui::TextEdit::singleline(&mut app.port_search)
            .hint_text("Filter by port, process name, PID, or address…")
            .desired_width(360.0),
    );
    ui.add_space(6.0);

    let needle = app.port_search.to_lowercase();
    card_frame(p).show(ui, |ui| {
        egui::Grid::new("ports_table")
            .striped(true)
            .num_columns(7)
            .spacing([14.0, 6.0])
            .show(ui, |ui| {
                for hdr in [
                    "Port",
                    "Family",
                    "Bind Address",
                    "PID",
                    "Process",
                    "Owner",
                    "Action",
                ] {
                    ui.label(RichText::new(hdr).strong().size(11.5).color(p.text_muted));
                }
                ui.end_row();

                for l in &snap.ports {
                    if !needle.is_empty()
                        && !l.port.to_string().contains(&needle)
                        && !l.process_name.to_lowercase().contains(&needle)
                        && !l.bind_addr.to_lowercase().contains(&needle)
                        && !l.pid.to_string().contains(&needle)
                    {
                        continue;
                    }
                    ui.label(RichText::new(l.port.to_string()).monospace().strong());
                    pill_badge(ui, l.ip_family.display_label(), p.info);
                    ui.label(RichText::new(&l.bind_addr).monospace().size(11.5));
                    ui.label(RichText::new(l.pid.to_string()).monospace().size(11.5));
                    ui.label(&l.process_name);
                    if l.is_managed {
                        pill_badge(ui, "Managed", p.ok);
                    } else if l.conflicts_with_service_id.is_some() {
                        pill_badge(ui, "Conflict", p.err);
                    } else {
                        pill_badge(ui, "External", p.text_muted);
                    }
                    if l.conflicts_with_service_id.is_some()
                        || (l.is_external && l.is_owned_by_current_user)
                    {
                        if ui.small_button("Resolve…").clicked() {
                            app.conflict_modal = Some(ConflictModalState {
                                listener: l.clone(),
                                conflicting_service_id: l.conflicts_with_service_id.clone(),
                                suggested_port: devpanel_core::system::find_next_free_port(
                                    l.port.saturating_add(1),
                                    100,
                                ),
                                confirmed_stop: false,
                            });
                        }
                    } else {
                        ui.label("");
                    }
                    ui.end_row();
                }
            });
    });
}

pub fn render_history_view(app: &mut DevPanelApp, ui: &mut egui::Ui, p: &Palette) {
    card_frame(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            pill_badge(ui, "Opt-In & In-Memory Only", p.info);
            ui.label(
                RichText::new(
                    "Raw shell history is never saved to disk or logged. Secrets are redacted and destructive/privileged commands are blocked automatically.",
                )
                .size(12.0)
                .color(p.text_secondary),
            );
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.checkbox(&mut app.history_zsh, "Zsh (~/.zsh_history)");
            ui.checkbox(&mut app.history_bash, "Bash (~/.bash_history)");
            ui.checkbox(&mut app.history_sessions, "Terminal Sessions (~/.zsh_sessions)");
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let label = if app.history_report.is_some() {
                "Re-scan History (Opt-In)"
            } else {
                "Consent & Scan History"
            };
            if ui.button(RichText::new(label).strong()).clicked() {
                let _ = app.engine.send(EngineCommand::ScanHistory {
                    include_zsh: app.history_zsh,
                    include_bash: app.history_bash,
                    include_terminal_sessions: app.history_sessions,
                    explicit_consent: true,
                });
            }
            if ui.button("Scan Selected Folder…").clicked() {
                app.open_folder_picker_scan();
            }
            ui.checkbox(&mut app.history_filter_verified_only, "Verified only");
        });
    });

    ui.add_space(10.0);

    if let Some(report) = app.history_report.clone() {
        ui.label(
            RichText::new(format!(
                "HISTORY CANDIDATES ({}) — parsed {} entries, {} blocked, {} redacted",
                report.projects.len(),
                report.total_entries_parsed,
                report.blocked_commands_count,
                report.redacted_commands_count
            ))
            .size(11.0)
            .strong()
            .color(p.text_muted),
        );
        ui.add_space(4.0);
        for disc in &report.projects {
            if app.history_filter_verified_only && disc.confidence != ConfidenceClass::Verified {
                continue;
            }
            render_discovered_card(app, ui, disc, p);
        }
    }

    if !app.folder_scan_results.is_empty() {
        ui.add_space(10.0);
        ui.label(
            RichText::new(format!(
                "FOLDER SCAN RESULTS ({})",
                app.folder_scan_results.len()
            ))
            .size(11.0)
            .strong()
            .color(p.text_muted),
        );
        ui.add_space(4.0);
        let items = app.folder_scan_results.clone();
        for disc in &items {
            render_discovered_card(app, ui, disc, p);
        }
    }
}

fn render_discovered_card(
    app: &mut DevPanelApp,
    ui: &mut egui::Ui,
    disc: &devpanel_core::history::DiscoveredProject,
    p: &Palette,
) {
    card_frame(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&disc.name).strong().size(14.0));
            pill_badge(
                ui,
                if disc.confidence == ConfidenceClass::Verified {
                    "Verified"
                } else {
                    "Uncertain"
                },
                if disc.confidence == ConfidenceClass::Verified {
                    p.ok
                } else {
                    p.warn
                },
            );
            if disc.already_added {
                pill_badge(ui, "Already Added", p.text_muted);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !disc.already_added
                    && ui
                        .button(RichText::new("Import for Review").strong())
                        .clicked()
                {
                    let selected: Vec<String> = app
                        .selected_history_cmds
                        .get(&disc.id)
                        .map(|s| s.iter().cloned().collect())
                        .unwrap_or_default();
                    let _ = app.engine.send(EngineCommand::ImportDiscovered {
                        project: disc.clone(),
                        selected_command_ids: selected,
                    });
                }
            });
        });
        ui.label(
            RichText::new(format!("{} — {}", disc.path.display(), disc.marker_summary))
                .monospace()
                .size(11.5)
                .color(p.text_muted),
        );

        if !disc.suggested_commands.is_empty() {
            let entry = app
                .selected_history_cmds
                .entry(disc.id.clone())
                .or_default();
            for cmd in &disc.suggested_commands {
                ui.horizontal(|ui| {
                    if cmd.blocked {
                        pill_badge(ui, "BLOCKED", p.err);
                    } else {
                        let mut checked = entry.contains(&cmd.id);
                        if ui.checkbox(&mut checked, "").changed() {
                            if checked {
                                entry.insert(cmd.id.clone());
                            } else {
                                entry.remove(&cmd.id);
                            }
                        }
                    }
                    ui.label(
                        RichText::new(&cmd.redacted_command)
                            .monospace()
                            .size(11.5)
                            .color(if cmd.blocked { p.err } else { p.text_secondary }),
                    );
                    if cmd.caution {
                        pill_badge(ui, "Caution", p.warn);
                    }
                });
            }
        }
    });
    ui.add_space(6.0);
}

pub fn render_merged_logs_view(app: &mut DevPanelApp, ui: &mut egui::Ui, p: &Palette) {
    card_frame(p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut app.log_search)
                    .hint_text("Search logs…")
                    .desired_width(240.0),
            );
            ui.checkbox(&mut app.log_regex, "Regex");
            ui.checkbox(&mut app.log_auto_scroll, "Auto-scroll");

            ui.separator();
            for (lbl, val) in [
                ("All", None),
                ("Stdout", Some(LogStream::Stdout)),
                ("Stderr", Some(LogStream::Stderr)),
                ("System", Some(LogStream::System)),
            ] {
                if ui
                    .selectable_label(app.log_stream_filter == val, lbl)
                    .clicked()
                {
                    app.log_stream_filter = val;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Clear All").clicked() {
                    let _ = app
                        .engine
                        .send(EngineCommand::ClearLogs { service_id: None });
                    app.merged_logs.clear();
                }
                if ui.small_button("Copy").clicked() {
                    let txt: String = app
                        .merged_logs
                        .iter()
                        .map(|e| format!("[{}] {}", e.service_name, e.plain))
                        .collect::<Vec<_>>()
                        .join("\n");
                    ui.ctx().copy_text(txt);
                    app.push_toast("Copied merged logs.", false);
                }
            });
        });

        if let Some(ref snap) = app.snap {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Services:").size(11.5).color(p.text_muted));
                for pr in &snap.projects {
                    for s in &pr.services {
                        let sel = app.log_selected_services.contains(&s.id);
                        if ui.selectable_label(sel, &s.name).clicked() {
                            if sel {
                                app.log_selected_services.remove(&s.id);
                            } else {
                                app.log_selected_services.insert(s.id.clone());
                            }
                        }
                    }
                }
            });
        }
    });

    ui.add_space(6.0);
    egui::Frame::new()
        .fill(p.bg_drawer)
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_height(460.0);
            egui::ScrollArea::vertical()
                .stick_to_bottom(app.log_auto_scroll)
                .show(ui, |ui| {
                    if app.merged_logs.is_empty() {
                        ui.label(RichText::new("No matching log entries.").color(p.text_muted));
                    } else {
                        for entry in &app.merged_logs {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} [{}]",
                                        entry.timestamp.format("%H:%M:%S"),
                                        entry.service_name
                                    ))
                                    .monospace()
                                    .size(11.0)
                                    .color(p.text_muted),
                                );
                                ui.label(spans_to_layout_job(&entry.spans, entry.stream, 11.5));
                            });
                        }
                    }
                });
        });
}

pub fn render_runtimes_view(app: &mut DevPanelApp, ui: &mut egui::Ui, p: &Palette) {
    let Some(snap) = app.snap.clone() else {
        return;
    };
    card_frame(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Login Shell Environment").size(14.5).strong());
            pill_badge(
                ui,
                if snap.shell_env_ok {
                    "Captured"
                } else {
                    "Fallback"
                },
                if snap.shell_env_ok { p.ok } else { p.warn },
            );
            ui.label(
                RichText::new(&snap.shell_name)
                    .monospace()
                    .color(p.text_muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Refresh Environment & Runtimes").clicked() {
                    let _ = app.engine.send(EngineCommand::RefreshRuntimesAndEnv);
                }
            });
        });
        if let Some(ref note) = snap.shell_note {
            ui.label(RichText::new(note).color(p.warn).size(12.0));
        }
    });

    ui.add_space(10.0);
    card_frame(p).show(ui, |ui| {
        ui.label(
            RichText::new(format!(
                "Node.js Installations ({})",
                snap.runtimes.node.len()
            ))
            .strong(),
        );
        ui.add_space(4.0);
        if snap.runtimes.node.is_empty() {
            ui.label(RichText::new("No Node.js versions detected.").color(p.text_muted));
        } else {
            for inst in &snap.runtimes.node {
                ui.horizontal(|ui| {
                    pill_badge(ui, inst.manager.display_name(), p.ok);
                    ui.label(RichText::new(&inst.version).strong());
                    ui.label(
                        RichText::new(inst.executable.display().to_string())
                            .monospace()
                            .size(11.0)
                            .color(p.text_muted),
                    );
                });
            }
        }
    });

    ui.add_space(10.0);
    card_frame(p).show(ui, |ui| {
        ui.label(
            RichText::new(format!(
                "Java / JDK Installations ({})",
                snap.runtimes.java.len()
            ))
            .strong(),
        );
        ui.add_space(4.0);
        if snap.runtimes.java.is_empty() {
            ui.label(RichText::new("No JDK installations detected.").color(p.text_muted));
        } else {
            for inst in &snap.runtimes.java {
                ui.horizontal(|ui| {
                    pill_badge(ui, inst.manager.display_name(), p.info);
                    ui.label(RichText::new(&inst.version).strong());
                    ui.label(
                        RichText::new(inst.home_dir.display().to_string())
                            .monospace()
                            .size(11.0)
                            .color(p.text_muted),
                    );
                });
            }
        }
    });
}

pub fn render_mcp_security_view(app: &mut DevPanelApp, ui: &mut egui::Ui, p: &Palette) {
    let Some(snap) = app.snap.clone() else {
        return;
    };
    card_frame(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("MCP Server Integration (rmcp)").size(15.0).strong());
            pill_badge(
                ui,
                if snap.uds_listening { "UDS 0600 Online" } else { "Offline" },
                if snap.uds_listening { p.ok } else { p.err },
            );
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!("Socket: {}", snap.paths.socket_path.display()))
                .monospace()
                .size(11.5)
                .color(p.text_secondary),
        );
        ui.label(
            RichText::new("Exposed tools (strict allowlist): list_projects, list_services, get_service_status, start_service, stop_service, restart_service, read_logs")
                .size(12.0)
                .color(p.text_muted),
        );
        ui.add_space(6.0);
        let snippet = r#"{
  "mcpServers": {
    "devpanel": {
      "command": "/Applications/DevPanel.app/Contents/MacOS/devpanel-mcp"
    }
  }
}"#;
        ui.horizontal(|ui| {
            if ui.button("Copy MCP Client JSON").clicked() {
                ui.ctx().copy_text(snippet.to_string());
                app.push_toast("Copied MCP stdio configuration.", false);
            }
        });
    });

    ui.add_space(10.0);
    card_frame(p).show(ui, |ui| {
        ui.label(RichText::new("Localhost Streamable HTTP Auth Token (0600)").strong());
        ui.horizontal(|ui| {
            let shown = if app.reveal_mcp_token {
                snap.mcp_token.clone()
            } else {
                "•".repeat(24)
            };
            ui.label(RichText::new(shown).monospace().size(11.5));
            if ui
                .small_button(if app.reveal_mcp_token {
                    "Hide"
                } else {
                    "Reveal"
                })
                .clicked()
            {
                app.reveal_mcp_token = !app.reveal_mcp_token;
            }
            if ui.small_button("Copy Token").clicked() {
                ui.ctx().copy_text(snap.mcp_token.clone());
                app.push_toast("Copied MCP bearer token.", false);
            }
            if ui.small_button("Rotate Token").clicked() {
                let _ = app.engine.send(EngineCommand::RotateMcpToken);
            }
        });
        ui.horizontal(|ui| {
            ui.label("HTTP Port:");
            ui.add(egui::TextEdit::singleline(&mut app.http_port_draft).desired_width(80.0));
            if ui.small_button("Save Port").clicked()
                && let Ok(port) = app.http_port_draft.parse::<u16>()
                && port > 0
            {
                let mut cfg = snap.config.clone();
                cfg.mcp.http_port = port;
                let _ = app
                    .engine
                    .send(EngineCommand::UpdateAppConfig { config: cfg });
            }
        });
        ui.label(
            RichText::new(format!(
                "Run HTTP mode manually: devpanel-mcp --http --port {}",
                snap.config.mcp.http_port
            ))
            .monospace()
            .size(11.0)
            .color(p.text_muted),
        );
    });

    ui.add_space(10.0);
    card_frame(p).show(ui, |ui| {
        ui.label(RichText::new("Registered Feature Modules").strong());
        for m in &snap.modules {
            ui.horizontal(|ui| {
                pill_badge(ui, &format!("Phase {}", m.phase), p.accent);
                ui.label(RichText::new(&m.name).strong());
                ui.label(RichText::new(&m.description).size(11.5).color(p.text_muted));
            });
        }
    });

    ui.add_space(10.0);
    card_frame(p).show(ui, |ui| {
        ui.label(RichText::new("Recent Security & Audit Events").strong());
        for ev in snap.audit_events.iter().take(20) {
            ui.horizontal(|ui| {
                status_dot(ui, if ev.ok { p.ok } else { p.err }, 7.0);
                ui.label(
                    RichText::new(ev.timestamp.format("%H:%M:%S").to_string())
                        .monospace()
                        .size(11.0)
                        .color(p.text_muted),
                );
                pill_badge(ui, &ev.category, p.info);
                ui.label(RichText::new(format!("{}: {}", ev.action, ev.detail)).size(11.5));
            });
        }
    });
}

pub fn render_settings_view(app: &mut DevPanelApp, ui: &mut egui::Ui, p: &Palette) {
    let Some(snap) = app.snap.clone() else {
        return;
    };
    let mut cfg = snap.config.clone();
    let mut changed = false;

    card_frame(p).show(ui, |ui| {
        ui.label(RichText::new("Appearance & Window Lifecycle").strong());
        ui.horizontal(|ui| {
            ui.label("Theme:");
            for (lbl, mode) in [("Dark", ThemeMode::Dark), ("Light", ThemeMode::Light)] {
                if ui
                    .selectable_label(cfg.general.theme == mode, lbl)
                    .clicked()
                {
                    cfg.general.theme = mode;
                    changed = true;
                }
            }
        });
        changed |= ui
            .checkbox(
                &mut cfg.general.close_to_tray,
                "Keep running in menu bar when window is closed",
            )
            .changed();
        changed |= ui
            .checkbox(
                &mut cfg.general.capture_login_shell_env,
                "Capture login-shell PATH & env on startup",
            )
            .changed();
        changed |= ui
            .checkbox(
                &mut cfg.lan.enabled,
                "Allow opt-in LAN QR exposure (still confirms per service)",
            )
            .changed();
        if ui
            .checkbox(
                &mut cfg.history.opted_in,
                "Opt-in to in-memory shell history scanning",
            )
            .changed()
        {
            changed = true;
        }
    });

    ui.add_space(10.0);
    card_frame(p).show(ui, |ui| {
        ui.label(RichText::new("Crash Recovery Defaults").strong());
        ui.horizontal(|ui| {
            for (lbl, pol) in [
                ("Disabled", RestartPolicy::Disabled),
                ("On Failure", RestartPolicy::OnFailure),
                ("Always", RestartPolicy::Always),
            ] {
                if ui
                    .selectable_label(cfg.crash_recovery.policy == pol, lbl)
                    .clicked()
                {
                    cfg.crash_recovery.policy = pol;
                    changed = true;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Max retries:");
            changed |= ui
                .add(egui::DragValue::new(&mut cfg.crash_recovery.max_retries).range(1..=20))
                .changed();
            ui.label("Initial delay (ms):");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut cfg.crash_recovery.initial_delay_ms)
                        .range(250..=15_000),
                )
                .changed();
        });
    });

    if changed {
        let _ = app
            .engine
            .send(EngineCommand::UpdateAppConfig { config: cfg });
    }

    ui.add_space(10.0);
    card_frame(p).show(ui, |ui| {
        ui.label(RichText::new("Configuration & Extension Files (schema_version = 1)").strong());
        ui.label(
            RichText::new(format!("Config dir: {}", snap.paths.config_dir.display()))
                .monospace()
                .size(11.5),
        );
        ui.label(
            RichText::new(format!("Data dir:   {}", snap.paths.data_dir.display()))
                .monospace()
                .size(11.5),
        );
        ui.label(
            RichText::new(format!("Backups stored: {}", snap.backups.len()))
                .size(12.0)
                .color(p.text_muted),
        );
        ui.horizontal(|ui| {
            if ui.button("Open Config Folder").clicked() {
                let _ = open::that(&snap.paths.config_dir);
            }
            if ui.button("Reload TOML Config").clicked() {
                let _ = app.engine.send(EngineCommand::ReloadConfig);
            }
        });
    });
}
