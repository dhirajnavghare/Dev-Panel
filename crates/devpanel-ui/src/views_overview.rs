use crate::app::{
    ActionEditorState, ConfirmDelete, DevPanelApp, DrawerTab, LanConfirmState, NavView,
    ProbeKindChoice, ProjectsTab, ServiceEditorState, ServicesTab,
};
use crate::design_system::{
    Icon, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_HERO, TEXT_META,
    TEXT_MONO, TEXT_SECTION, card, compact_button, danger_button, draw_icon, empty_state,
    error_banner, filter_chip, format_duration, header_with_actions, icon_button, inset_panel,
    lifecycle_badge_info, metric_tile, primary_button, responsive_two_col, search_field,
    secondary_button, section_header, segmented_tabs, status_badge, time_greeting, tinted_banner,
};
use crate::theme::{Palette, format_bytes};
use devpanel_core::history::ConfidenceClass;
use devpanel_core::models::{
    CommandSource, Project, ReadinessProbe, RestartPolicy, ServiceLifecycle, ServiceRuntimeStatus,
};
use devpanel_core::runtime::EngineCommand;
use egui::{Align, Layout, RichText, Ui};
use std::collections::BTreeSet;
use uuid::Uuid;

// =========================================================================
// A. OVERVIEW DASHBOARD
// Immediately answers: 1) What's running? 2) Is anything wrong? 3) What next?
// =========================================================================

pub fn render_overview(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    let Some(snap) = app.snap.clone() else {
        ui.vertical_centered(|ui| {
            ui.add_space(60.0);
            ui.spinner();
            ui.add_space(SPACE_SM);
            ui.label(
                RichText::new("Starting DevPanel background runtime…")
                    .size(TEXT_BODY)
                    .color(p.text_muted),
            );
        });
        return;
    };

    let counts = app.counts();

    // Friendly greeting header (responsive: stacks actions cleanly when narrow)
    let greeting_sub = if counts.running > 0 {
        format!(
            "{} service(s) running across {} project(s).",
            counts.running, counts.active_projects
        )
    } else if counts.total_projects > 0 {
        "Everything is quiet. Start a project or profile when you're ready.".into()
    } else {
        "Add your first project folder to run local services without the terminal.".into()
    };
    if ui.available_width() >= 580.0 {
        ui.horizontal(|ui| {
            let max_left = (ui.available_width() * 0.60).max(200.0);
            ui.allocate_ui_with_layout(
                egui::vec2(max_left, 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.label(
                        RichText::new(time_greeting())
                            .size(TEXT_HERO)
                            .strong()
                            .color(p.text_primary),
                    );
                    ui.label(
                        RichText::new(&greeting_sub)
                            .size(TEXT_BODY)
                            .color(p.text_secondary),
                    );
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if primary_button(ui, p, Some(Icon::Plus), "Add Project").clicked() {
                    app.open_folder_picker_add_project();
                }
                if counts.total_services > 0
                    && secondary_button(ui, p, Some(Icon::Logs), "Live Logs").clicked()
                {
                    app.active_view = NavView::Services;
                    app.services_tab = ServicesTab::LiveLogs;
                    app.fetch_merged_logs_now();
                }
            });
        });
    } else {
        ui.label(
            RichText::new(time_greeting())
                .size(TEXT_HERO)
                .strong()
                .color(p.text_primary),
        );
        ui.label(
            RichText::new(&greeting_sub)
                .size(TEXT_BODY)
                .color(p.text_secondary),
        );
        ui.add_space(SPACE_XS);
        ui.horizontal_wrapped(|ui| {
            if primary_button(ui, p, Some(Icon::Plus), "Add Project").clicked() {
                app.open_folder_picker_add_project();
            }
            if counts.total_services > 0
                && secondary_button(ui, p, Some(Icon::Logs), "Live Logs").clicked()
            {
                app.active_view = NavView::Services;
                app.services_tab = ServicesTab::LiveLogs;
                app.fetch_merged_logs_now();
            }
        });
    }

    ui.add_space(SPACE_LG);

    // Config recovery notices if any
    for notice in &snap.config_notices {
        error_banner(
            ui,
            p,
            "Configuration recovered automatically",
            &notice.message,
            "Review your config in Settings → Advanced and restore a backup if needed.",
            notice
                .backup_path
                .as_ref()
                .map(|b| b.to_string_lossy().into_owned())
                .as_deref(),
            &notice.file.to_string_lossy(),
        );
        ui.add_space(SPACE_SM);
    }

    // Top KPI row: balanced 4-column grid (wraps cleanly to 2x2 on narrow widths)
    let health_label = if counts.issues > 0 {
        "Needs Attention"
    } else if snap.doctor.warning_count > 0 {
        "Good (Tips)"
    } else {
        "Healthy"
    };
    let health_color = if counts.issues > 0 {
        p.err
    } else if snap.doctor.warning_count > 0 {
        p.warn
    } else {
        p.ok
    };
    let health_sub = format!(
        "{} OK · {} warn · {} issue",
        snap.doctor.ok_count, snap.doctor.warning_count, snap.doctor.error_count
    );
    let port_sub = if counts.port_conflicts == 0 {
        "All clear"
    } else {
        "Click to resolve"
    };
    let render_kpi = |ui: &mut Ui, idx: usize, app: &mut DevPanelApp| match idx {
        0 => {
            if metric_tile(
                ui,
                p,
                Icon::Services,
                "Running Services",
                &format!("{}", counts.running),
                &format!("of {} configured", counts.total_services),
                if counts.running > 0 {
                    p.ok
                } else {
                    p.text_muted
                },
            )
            .clicked()
            {
                app.active_view = NavView::Services;
                app.services_tab = ServicesTab::ProjectServices;
            }
        }
        1 => {
            if metric_tile(
                ui,
                p,
                Icon::Projects,
                "Active Projects",
                &format!("{}", counts.active_projects),
                &format!("of {} total", counts.total_projects),
                if counts.active_projects > 0 {
                    p.accent
                } else {
                    p.text_muted
                },
            )
            .clicked()
            {
                app.active_view = NavView::Projects;
            }
        }
        2 => {
            if metric_tile(
                ui,
                p,
                Icon::Heart,
                "System Health",
                health_label,
                &health_sub,
                health_color,
            )
            .clicked()
            {
                app.active_view = NavView::Activity;
                app.activity_tab = crate::app::ActivityTab::HealthDoctor;
            }
        }
        _ => {
            if metric_tile(
                ui,
                p,
                Icon::Ports,
                "Port Conflicts",
                &format!("{}", counts.port_conflicts),
                port_sub,
                if counts.port_conflicts == 0 {
                    p.ok
                } else {
                    p.err
                },
            )
            .clicked()
            {
                app.active_view = NavView::Ports;
                let _ = app.engine.send(EngineCommand::RefreshPorts);
            }
        }
    };
    if ui.available_width() >= 860.0 {
        ui.columns(4, |cols| {
            for (i, col) in cols.iter_mut().enumerate() {
                render_kpi(col, i, app);
            }
        });
    } else {
        ui.columns(2, |cols| {
            render_kpi(&mut cols[0], 0, app);
            render_kpi(&mut cols[1], 1, app);
        });
        ui.add_space(SPACE_SM);
        ui.columns(2, |cols| {
            render_kpi(&mut cols[0], 2, app);
            render_kpi(&mut cols[1], 3, app);
        });
    }

    ui.add_space(SPACE_LG);

    // First-run empty state vs active dashboard body
    if snap.projects.is_empty() {
        empty_state(
            ui,
            p,
            Icon::Sparkle,
            "Set up your local workspace",
            "DevPanel automatically detects Maven, Gradle, Spring Boot, Next.js, Vite, Laravel, Rust, and Docker Compose projects.",
            p.accent,
            |ui| {
                if primary_button(ui, p, Some(Icon::Folder), "Add Project Folder").clicked() {
                    app.open_folder_picker_add_project();
                }
                if secondary_button(ui, p, Some(Icon::Search), "Discover Projects").clicked() {
                    app.active_view = NavView::Projects;
                    app.projects_tab = ProjectsTab::Discover;
                }
                if secondary_button(ui, p, Some(Icon::Sparkle), "Open Setup Guide").clicked() {
                    app.onboarding_step = 0;
                    app.onboarding_force_open = true;
                }
            },
        );
        ui.add_space(SPACE_LG);
    } else {
        // Issues alert if anything is wrong (answers "Is anything wrong?")
        let show_unapproved = app.notify_on_approval && counts.unapproved > 0;
        let show_port_warn = app.notify_on_port_conflict && counts.port_conflicts > 0;
        if counts.issues > 0 || show_unapproved || show_port_warn || !snap.docker.any_daemon_ready {
            card(p).show(ui, |ui| {
                section_header(ui, p, "Recommended Next Steps", None);
                ui.add_space(SPACE_SM);
                ui.spacing_mut().item_spacing.y = SPACE_XS + 2.0;
                if show_port_warn {
                    tinted_banner(p.warn).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            draw_icon(ui, Icon::Ports, 15.0, p.warn);
                            ui.label(
                                RichText::new(format!(
                                    "{} port conflict(s) detected across configured services.",
                                    counts.port_conflicts
                                ))
                                .size(TEXT_BODY),
                            );
                            if secondary_button(ui, p, Some(Icon::Ports), "Inspect Ports").clicked()
                            {
                                app.active_view = NavView::Ports;
                                let _ = app.engine.send(EngineCommand::RefreshPorts);
                            }
                        });
                    });
                }
                if counts.issues > 0 {
                    tinted_banner(p.err).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            draw_icon(ui, Icon::Alert, 15.0, p.err);
                            ui.label(
                                RichText::new(format!(
                                    "{} service(s) failed, crashed, or hit a port conflict.",
                                    counts.issues
                                ))
                                .size(TEXT_BODY),
                            );
                            if secondary_button(ui, p, Some(Icon::Wrench), "Diagnose").clicked() {
                                app.active_view = NavView::Activity;
                                app.activity_tab = crate::app::ActivityTab::HealthDoctor;
                            }
                        });
                    });
                }
                if show_unapproved {
                    tinted_banner(p.warn).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            draw_icon(ui, Icon::Shield, 15.0, p.warn);
                            ui.label(
                                RichText::new(format!(
                                    "{} detected command(s) are waiting for your review before first launch.",
                                    counts.unapproved
                                ))
                                .size(TEXT_BODY),
                            );
                            if secondary_button(ui, p, Some(Icon::Check), "Review Commands")
                                .clicked()
                            {
                                app.active_view = NavView::Services;
                                app.services_tab = ServicesTab::ProjectServices;
                            }
                        });
                    });
                }
                if !snap.docker.any_daemon_ready {
                    tinted_banner(p.info).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            draw_icon(ui, Icon::Info, 15.0, p.info);
                            ui.label(
                                RichText::new(
                                    snap.docker
                                        .summary_warning
                                        .as_deref()
                                        .unwrap_or("Docker daemon is currently stopped."),
                                )
                                .size(TEXT_BODY)
                                .color(p.text_secondary),
                            );
                            if secondary_button(ui, p, Some(Icon::Refresh), "Re-check").clicked() {
                                let _ = app.engine.send(EngineCommand::RefreshDocker);
                            }
                        });
                    });
                }
            });
            ui.add_space(SPACE_LG);
        }

        // Responsive two-column dashboard: collapses cleanly to 1 column when narrow
        responsive_two_col(
            ui,
            760.0,
            app,
            |ui, app| {
                card(p).show(ui, |ui| {
                    header_with_actions(ui, p, "Projects", Some("Recently updated"), 320.0, |ui| {
                        if secondary_button(ui, p, Some(Icon::ArrowRight), "View All").clicked() {
                            app.active_view = NavView::Projects;
                        }
                    });
                    ui.add_space(SPACE_SM);
                    let mut recent: Vec<Project> = snap.projects.clone();
                    let favs = &snap.config.favorite_project_ids;
                    recent.sort_by(|a, b| {
                        let af = favs.contains(&a.id);
                        let bf = favs.contains(&b.id);
                        bf.cmp(&af).then_with(|| b.updated_at.cmp(&a.updated_at))
                    });
                    for pr in recent.iter().take(5) {
                        let running = pr
                            .services
                            .iter()
                            .filter(|s| {
                                snap.statuses
                                    .get(&s.id)
                                    .is_some_and(|st| st.lifecycle == ServiceLifecycle::Running)
                            })
                            .count();
                        inset_panel(p).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                draw_icon(
                                    ui,
                                    if running > 0 { Icon::Dot } else { Icon::Folder },
                                    14.0,
                                    if running > 0 { p.ok } else { p.text_muted },
                                );
                                let max_left = (ui.available_width() - 118.0).max(80.0);
                                ui.allocate_ui_with_layout(
                                    egui::vec2(max_left, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.y = 1.0;
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&pr.name).strong().size(TEXT_BODY),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(pr.root_path.to_string_lossy().as_ref());
                                        ui.label(
                                            RichText::new(format!(
                                                "{running}/{} running",
                                                pr.services.len()
                                            ))
                                            .size(TEXT_META)
                                            .color(p.text_muted),
                                        );
                                    },
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if secondary_button(ui, p, None, "Open").clicked() {
                                        app.selected_project_id = Some(pr.id.clone());
                                        app.active_view = NavView::Projects;
                                        app.projects_tab = ProjectsTab::Workspace;
                                        let _ = app.engine.send(EngineCommand::LoadEnvViews {
                                            project_id: pr.id.clone(),
                                        });
                                    }
                                    if running > 0 {
                                        if icon_button(
                                            ui,
                                            p,
                                            Icon::Stop,
                                            "Stop project services",
                                            Some(p.err),
                                        )
                                        .clicked()
                                        {
                                            let _ =
                                                app.engine.send(EngineCommand::StopAllProject {
                                                    project_id: pr.id.clone(),
                                                });
                                        }
                                    } else if icon_button(
                                        ui,
                                        p,
                                        Icon::Play,
                                        "Start project services",
                                        Some(p.ok),
                                    )
                                    .clicked()
                                    {
                                        let _ = app.engine.send(EngineCommand::StartAllProject {
                                            project_id: pr.id.clone(),
                                        });
                                    }
                                });
                            });
                        });
                        ui.add_space(SPACE_XS);
                    }
                });
            },
            |ui, app| {
                ui.vertical(|ui| {
                    card(p).show(ui, |ui| {
                        section_header(ui, p, "Quick Actions", None);
                        ui.add_space(SPACE_SM);
                        ui.horizontal_wrapped(|ui| {
                            if secondary_button(ui, p, Some(Icon::Play), "Start All").clicked() {
                                let _ = app.engine.send(EngineCommand::StartAll);
                            }
                            if secondary_button(ui, p, Some(Icon::Stop), "Stop All").clicked() {
                                let _ = app.engine.send(EngineCommand::StopAll);
                            }
                            if secondary_button(ui, p, Some(Icon::Search), "Launcher").clicked() {
                                app.cmd_palette_open = false;
                                app.launcher.open = true;
                                app.launcher.query.clear();
                                app.launcher.selected_idx = 0;
                            }
                            if secondary_button(ui, p, Some(Icon::Folder), "Files").clicked() {
                                app.active_view = NavView::Files;
                            }
                            if secondary_button(ui, p, Some(Icon::Layers), "Workspaces").clicked() {
                                app.active_view = NavView::Workspaces;
                            }
                            if secondary_button(ui, p, Some(Icon::Cpu), "Processes").clicked() {
                                app.active_view = NavView::Processes;
                                app.monitor_state.refresh_processes();
                            }
                            if secondary_button(ui, p, Some(Icon::HardDrive), "Storage").clicked() {
                                app.active_view = NavView::Storage;
                            }
                            if secondary_button(ui, p, Some(Icon::Heart), "Health Doctor").clicked()
                            {
                                app.active_view = NavView::Activity;
                                app.activity_tab = crate::app::ActivityTab::HealthDoctor;
                                let _ = app.engine.send(EngineCommand::RunDoctor);
                            }
                        });
                        if !snap.config.favorite_dirs.is_empty() {
                            ui.add_space(SPACE_XS);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new("Favorites:")
                                        .size(TEXT_CAPTION)
                                        .color(p.text_muted),
                                );
                                for fav in snap.config.favorite_dirs.iter().take(5) {
                                    let raw_name = fav
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or("/");
                                    if secondary_button(ui, p, Some(Icon::Star), raw_name)
                                        .on_hover_text(fav.to_string_lossy().as_ref())
                                        .clicked()
                                    {
                                        app.explorer.navigate_to(fav.clone());
                                        app.active_view = NavView::Files;
                                    }
                                }
                            });
                        }
                    });
                    ui.add_space(SPACE_MD);
                    card(p).show(ui, |ui| {
                        header_with_actions(ui, p, "Recent Activity", None, 300.0, |ui| {
                            if secondary_button(ui, p, Some(Icon::ArrowRight), "See All").clicked()
                            {
                                app.active_view = NavView::Activity;
                                app.activity_tab = crate::app::ActivityTab::Events;
                            }
                        });
                        ui.add_space(SPACE_SM);
                        if snap.audit_events.is_empty() {
                            ui.label(
                                RichText::new(
                                    "Important actions like starts, stops, and approvals appear here.",
                                )
                                .size(TEXT_META)
                                .color(p.text_muted),
                            );
                        } else {
                            for ev in snap.audit_events.iter().take(5) {
                                ui.horizontal(|ui| {
                                    draw_icon(
                                        ui,
                                        if ev.ok { Icon::Check } else { Icon::Alert },
                                        12.0,
                                        if ev.ok { p.ok } else { p.err },
                                    );
                                    let msg = format!("{}: {}", ev.action, ev.detail);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&msg)
                                                .size(TEXT_META)
                                                .color(p.text_secondary),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(msg);
                                });
                            }
                        }
                    });
                });
            },
        );
    }
}

// =========================================================================
// B. PROJECTS (Workspace + Discover sub-tabs)
// =========================================================================

pub fn render_projects(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    if ui.available_width() >= 560.0 {
        ui.horizontal(|ui| {
            segmented_tabs(
                ui,
                p,
                &mut app.projects_tab,
                &[
                    (ProjectsTab::Workspace, Icon::Projects, "My Projects"),
                    (ProjectsTab::Discover, Icon::Search, "Discover & History"),
                ],
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if primary_button(ui, p, Some(Icon::Plus), "Add Project").clicked() {
                    app.open_folder_picker_add_project();
                }
                if secondary_button(ui, p, Some(Icon::Folder), "New Group").clicked() {
                    app.group_modal_open = true;
                }
            });
        });
    } else {
        segmented_tabs(
            ui,
            p,
            &mut app.projects_tab,
            &[
                (ProjectsTab::Workspace, Icon::Projects, "My Projects"),
                (ProjectsTab::Discover, Icon::Search, "Discover & History"),
            ],
        );
        ui.add_space(SPACE_XS);
        ui.horizontal_wrapped(|ui| {
            if primary_button(ui, p, Some(Icon::Plus), "Add Project").clicked() {
                app.open_folder_picker_add_project();
            }
            if secondary_button(ui, p, Some(Icon::Folder), "New Group").clicked() {
                app.group_modal_open = true;
            }
        });
    }

    ui.add_space(SPACE_LG);

    match app.projects_tab {
        ProjectsTab::Workspace => render_projects_workspace(app, ui, p),
        ProjectsTab::Discover => render_projects_discover(app, ui, p),
    }
}

fn render_projects_workspace(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    let Some(snap) = app.snap.clone() else {
        return;
    };

    if snap.projects.is_empty() {
        empty_state(
            ui,
            p,
            Icon::Folder,
            "No projects yet",
            "Select a local folder and DevPanel will detect its stack, ports, and runnable services automatically.",
            p.accent,
            |ui| {
                if primary_button(ui, p, Some(Icon::Plus), "Select Project Folder").clicked() {
                    app.open_folder_picker_add_project();
                }
                if secondary_button(ui, p, Some(Icon::Search), "Scan Workspace Folder").clicked() {
                    app.open_folder_picker_scan();
                }
            },
        );
        return;
    }

    // Filter toolbar
    ui.horizontal_wrapped(|ui| {
        search_field(ui, p, &mut app.project_search, "Search projects…", 240.0);
        if !snap.groups.is_empty() {
            let cur_lbl = app
                .project_group_filter
                .as_ref()
                .and_then(|gid| snap.groups.iter().find(|g| &g.id == gid))
                .map(|g| g.name.as_str())
                .unwrap_or("All Groups");
            egui::ComboBox::from_id_salt("proj_list_grp_filter")
                .selected_text(cur_lbl)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(app.project_group_filter.is_none(), "All Groups")
                        .clicked()
                    {
                        app.project_group_filter = None;
                    }
                    for g in &snap.groups {
                        if ui
                            .selectable_label(
                                app.project_group_filter.as_deref() == Some(g.id.as_str()),
                                &g.name,
                            )
                            .clicked()
                        {
                            app.project_group_filter = Some(g.id.clone());
                        }
                    }
                });
        }
    });

    ui.add_space(SPACE_MD);

    let needle = app.project_search.to_lowercase();
    let visible_projects: Vec<Project> = snap
        .projects
        .iter()
        .filter(|pr| {
            let match_grp = app.project_group_filter.is_none()
                || pr.group_id.as_deref() == app.project_group_filter.as_deref();
            let match_txt = needle.is_empty()
                || pr.name.to_lowercase().contains(&needle)
                || pr
                    .root_path
                    .to_string_lossy()
                    .to_lowercase()
                    .contains(&needle);
            match_grp && match_txt
        })
        .cloned()
        .collect();

    // Horizontal project selector chips (visually distinct from primary CTAs)
    ui.horizontal_wrapped(|ui| {
        for pr in &visible_projects {
            let selected = app.selected_project_id.as_deref() == Some(pr.id.as_str());
            let running = pr
                .services
                .iter()
                .filter(|s| {
                    snap.statuses
                        .get(&s.id)
                        .is_some_and(|st| st.lifecycle == ServiceLifecycle::Running)
                })
                .count();
            let lbl = format!("{} ({running}/{})", pr.name, pr.services.len());
            if filter_chip(ui, p, selected, &lbl)
                .on_hover_text(pr.root_path.to_string_lossy().as_ref())
                .clicked()
                && !selected
            {
                app.selected_project_id = Some(pr.id.clone());
                let _ = app.engine.send(EngineCommand::LoadEnvViews {
                    project_id: pr.id.clone(),
                });
            }
        }
    });

    if visible_projects.is_empty() {
        empty_state(
            ui,
            p,
            Icon::Search,
            "No matching projects",
            "Try clearing your search or group filter.",
            p.text_muted,
            |ui| {
                if secondary_button(ui, p, None, "Clear Filters").clicked() {
                    app.project_search.clear();
                    app.project_group_filter = None;
                }
            },
        );
        return;
    }

    let Some(project) = visible_projects
        .iter()
        .find(|pr| app.selected_project_id.as_deref() == Some(pr.id.as_str()))
        .or_else(|| visible_projects.first())
        .cloned()
    else {
        return;
    };

    ui.add_space(SPACE_MD);

    // Project Detail Header Card (responsive: stacks action cluster cleanly when narrow)
    card(p).show(ui, |ui| {
        let render_title = |ui: &mut Ui, app: &mut DevPanelApp| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&project.name)
                        .size(20.0)
                        .strong()
                        .color(p.text_primary),
                );
                let is_fav_proj = snap.config.favorite_project_ids.contains(&project.id);
                if icon_button(
                    ui,
                    p,
                    Icon::Star,
                    if is_fav_proj {
                        "Unfavorite project"
                    } else {
                        "Favorite project"
                    },
                    is_fav_proj.then_some(p.warn),
                )
                .clicked()
                {
                    let mut cfg = snap.config.clone();
                    if let Some(pos) = cfg
                        .favorite_project_ids
                        .iter()
                        .position(|id| id == &project.id)
                    {
                        cfg.favorite_project_ids.remove(pos);
                    } else {
                        cfg.favorite_project_ids.push(project.id.clone());
                    }
                    let _ = app
                        .engine
                        .send(EngineCommand::UpdateAppConfig { config: cfg });
                }
                for stack in &project.detected_stacks {
                    status_badge(ui, Icon::Layers, stack.display_name(), p.accent);
                }
            });
            ui.add(
                egui::Label::new(
                    RichText::new(project.root_path.to_string_lossy().as_ref())
                        .monospace()
                        .size(TEXT_META)
                        .color(p.text_muted),
                )
                .truncate(),
            )
            .on_hover_text(project.root_path.to_string_lossy().as_ref());
        };
        let render_actions = |ui: &mut Ui, app: &mut DevPanelApp| {
            if primary_button(ui, p, Some(Icon::Play), "Start All").clicked() {
                let _ = app.engine.send(EngineCommand::StartAllProject {
                    project_id: project.id.clone(),
                });
            }
            if secondary_button(ui, p, Some(Icon::Stop), "Stop All").clicked() {
                let _ = app.engine.send(EngineCommand::StopAllProject {
                    project_id: project.id.clone(),
                });
            }
            if secondary_button(ui, p, Some(Icon::Plus), "Add Service").clicked() {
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
            if icon_button(
                ui,
                p,
                Icon::Refresh,
                "Re-detect stack, ports & quick actions",
                None,
            )
            .clicked()
            {
                app.expo_info_cache.remove(&project.id);
                app.workbench_cache.remove(&project.id);
                let _ = app.engine.send(EngineCommand::RedetectProject {
                    project_id: project.id.clone(),
                });
            }
            if icon_button(ui, p, Icon::Terminal, "Open Terminal here", None).clicked() {
                let _ = devpanel_core::macos_native::open_in_terminal(&project.root_path);
            }
            if icon_button(ui, p, Icon::Folder, "Browse in File Explorer", None).clicked() {
                app.explorer.navigate_to(project.root_path.clone());
                app.active_view = NavView::Files;
            }
            if icon_button(ui, p, Icon::ExternalLink, "Open folder in Finder", None).clicked()
                && let Err(e) = devpanel_core::macos_native::open_with_default(&project.root_path)
            {
                app.push_toast(e.to_string(), true);
            }
            if icon_button(
                ui,
                p,
                Icon::Trash,
                "Remove project from DevPanel",
                Some(p.err),
            )
            .clicked()
            {
                app.confirm_delete = Some(ConfirmDelete::Project {
                    id: project.id.clone(),
                    name: project.name.clone(),
                });
            }
        };

        if ui.available_width() >= 860.0 {
            ui.horizontal(|ui| {
                let max_left = (ui.available_width() - 430.0).max(200.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(max_left, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| render_title(ui, app),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.horizontal_wrapped(|ui| render_actions(ui, app));
                });
            });
        } else {
            render_title(ui, app);
            ui.add_space(SPACE_SM);
            ui.horizontal_wrapped(|ui| render_actions(ui, app));
        }

        ui.add_space(SPACE_SM);
        ui.separator();
        ui.add_space(SPACE_SM);

        // Runtime & Group row (each label paired with its ComboBox and width-capped)
        ui.horizontal_wrapped(|ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Node.js:")
                        .size(TEXT_META)
                        .color(p.text_muted),
                );
                let cur_node = project
                    .runtime
                    .node_version
                    .as_deref()
                    .and_then(|v| {
                        snap.runtimes
                            .node
                            .iter()
                            .find(|i| i.id == v || i.version == v)
                            .map(|i| i.label.clone())
                            .or_else(|| Some(v.to_string()))
                    })
                    .unwrap_or_else(|| "System Default".into());
                egui::ComboBox::from_id_salt("proj_node_rt")
                    .width(180.0)
                    .selected_text(&cur_node)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(
                                project.runtime.node_version.is_none(),
                                "System Default",
                            )
                            .clicked()
                        {
                            let mut updated = project.clone();
                            updated.runtime.node_version = None;
                            let _ = app
                                .engine
                                .send(EngineCommand::UpdateProject { project: updated });
                        }
                        for inst in &snap.runtimes.node {
                            let sel = project.runtime.node_version.as_deref()
                                == Some(inst.id.as_str())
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
            });

            ui.horizontal(|ui| {
                ui.label(RichText::new("Java:").size(TEXT_META).color(p.text_muted));
                let cur_java = project
                    .runtime
                    .java_version
                    .as_deref()
                    .and_then(|v| {
                        snap.runtimes
                            .java
                            .iter()
                            .find(|i| i.id == v || i.version == v)
                            .map(|i| i.label.clone())
                            .or_else(|| Some(v.to_string()))
                    })
                    .unwrap_or_else(|| "System Default".into());
                egui::ComboBox::from_id_salt("proj_java_rt")
                    .width(180.0)
                    .selected_text(&cur_java)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(
                                project.runtime.java_version.is_none(),
                                "System Default",
                            )
                            .clicked()
                        {
                            let mut updated = project.clone();
                            updated.runtime.java_version = None;
                            let _ = app
                                .engine
                                .send(EngineCommand::UpdateProject { project: updated });
                        }
                        for inst in &snap.runtimes.java {
                            let sel = project.runtime.java_version.as_deref()
                                == Some(inst.id.as_str())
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
            });

            ui.horizontal(|ui| {
                ui.label(RichText::new("Group:").size(TEXT_META).color(p.text_muted));
                let cur_grp = project
                    .group_id
                    .as_ref()
                    .and_then(|gid| snap.groups.iter().find(|g| &g.id == gid))
                    .map(|g| g.name.as_str())
                    .unwrap_or("None");
                egui::ComboBox::from_id_salt("proj_group_sel")
                    .width(150.0)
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
    });

    ui.add_space(SPACE_MD);

    // Dedicated React Native / Expo Mobile Dev & Live QR Card
    let expo_info = app
        .expo_info_cache
        .entry(project.id.clone())
        .or_insert_with(|| devpanel_core::expo::inspect_expo_project(&project.root_path))
        .clone();
    if let Some(info) = expo_info {
        render_expo_dev_card(app, ui, p, &project, &info, &snap);
        ui.add_space(SPACE_MD);
    }

    // Unified Stack Workbench Cards for every other supported language & framework
    let workbenches = app
        .workbench_cache
        .entry(project.id.clone())
        .or_insert_with(|| {
            devpanel_core::stack_workbench::inspect_project_workbenches(
                &project.root_path,
                &project.detected_stacks,
                &project.services,
            )
        })
        .clone();
    for wb in &workbenches {
        render_stack_workbench_card(app, ui, p, &project, wb, &snap);
        ui.add_space(SPACE_MD);
    }

    // Project services list
    section_header(
        ui,
        p,
        &format!("Services ({})", project.services.len()),
        Some("Review detected commands before starting for the first time."),
    );
    ui.add_space(SPACE_XS);

    if project.services.is_empty() {
        empty_state(
            ui,
            p,
            Icon::Services,
            "No services configured",
            "Click Add Service above to add a runnable command for this project.",
            p.text_muted,
            |_| {},
        );
    } else {
        for svc in &project.services {
            let st = snap
                .statuses
                .get(&svc.id)
                .cloned()
                .unwrap_or_else(|| ServiceRuntimeStatus::stopped(&svc.id));
            render_service_row(app, ui, p, &project, svc, &st, &snap);
            ui.add_space(SPACE_SM);
        }
    }

    // Custom Actions
    ui.add_space(SPACE_MD);
    header_with_actions(
        ui,
        p,
        "Quick Actions",
        Some("Tests, builds, migrations & custom scripts"),
        420.0,
        |ui| {
            if secondary_button(ui, p, Some(Icon::Plus), "Add Action").clicked() {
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
        },
    );
    ui.add_space(SPACE_XS);
    card(p).show(ui, |ui| {
        if project.custom_actions.is_empty() {
            ui.label(
                RichText::new("No custom actions yet. Add one to run tests, builds, or migrations with one click.")
                    .size(TEXT_META)
                    .color(p.text_muted),
            );
        } else {
            ui.horizontal_wrapped(|ui| {
                for act in &project.custom_actions {
                    let cmd_preview = if act.args.is_empty() {
                        act.command.clone()
                    } else {
                        format!("{} {}", act.command, act.args.join(" "))
                    };
                    if act.approval.approved {
                        if secondary_button(ui, p, Some(Icon::Play), &act.name)
                            .on_hover_text(
                                act.description
                                    .as_deref()
                                    .filter(|d| !d.is_empty())
                                    .unwrap_or(&cmd_preview),
                            )
                            .clicked()
                        {
                            let _ = app.engine.send(EngineCommand::RunCustomAction {
                                project_id: project.id.clone(),
                                action_id: act.id.clone(),
                            });
                            app.drawer_open = true;
                            app.drawer_tab = DrawerTab::ActionOutput;
                        }
                    } else if secondary_button(
                        ui,
                        p,
                        Some(Icon::Shield),
                        &format!("Approve: {}", act.name),
                    )
                    .on_hover_text(format!("Approve command: {cmd_preview}"))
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

    // Masked .env Variables
    ui.add_space(SPACE_MD);
    header_with_actions(
        ui,
        p,
        "Environment Variables (.env)",
        Some("Secrets are masked by default and scrubbed from logs."),
        420.0,
        |ui| {
            if secondary_button(ui, p, Some(Icon::Refresh), "Load .env").clicked() {
                let _ = app.engine.send(EngineCommand::LoadEnvViews {
                    project_id: project.id.clone(),
                });
            }
        },
    );
    if let Some(entries) = app.env_views.get(&project.id).cloned() {
        ui.add_space(SPACE_XS);
        card(p).show(ui, |ui| {
            if entries.is_empty() {
                ui.label(
                    RichText::new("No .env files found in this project root.")
                        .size(TEXT_META)
                        .color(p.text_muted),
                );
            } else {
                egui::ScrollArea::horizontal()
                    .id_salt(("env_scroll", &project.id))
                    .show(ui, |ui| {
                        egui::Grid::new(("env_grid_ds", &project.id))
                            .striped(true)
                            .num_columns(3)
                            .spacing([16.0, 6.0])
                            .show(ui, |ui| {
                                for hdr in ["Key", "Value", "Action"] {
                                    ui.label(
                                        RichText::new(hdr)
                                            .strong()
                                            .size(TEXT_CAPTION)
                                            .color(p.text_muted),
                                    );
                                }
                                ui.end_row();
                                for entry in &entries {
                                    ui.label(
                                        RichText::new(&entry.key)
                                            .monospace()
                                            .strong()
                                            .size(TEXT_MONO),
                                    );
                                    let reveal_id = format!("{}:{}", project.id, entry.key);
                                    let revealed = app.revealed_env_keys.contains(&reveal_id);
                                    let display = if entry.is_secret && !revealed {
                                        &entry.masked_value
                                    } else {
                                        &entry.raw_value
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(display)
                                                .monospace()
                                                .size(TEXT_MONO)
                                                .color(p.text_secondary),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(display);
                                    if entry.is_secret {
                                        if compact_button(
                                            ui,
                                            if revealed { "Hide" } else { "Reveal" },
                                        )
                                        .clicked()
                                        {
                                            if revealed {
                                                app.revealed_env_keys.remove(&reveal_id);
                                            } else {
                                                app.revealed_env_keys.insert(reveal_id);
                                            }
                                        }
                                    } else {
                                        ui.label(
                                            RichText::new("—").size(TEXT_META).color(p.text_muted),
                                        );
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            }
        });
    }
}

fn draw_qr_matrix(ui: &mut Ui, p: &Palette, payload: &str) {
    match devpanel_core::lan::QrMatrix::generate(payload) {
        Ok(qr) => {
            let module_px = (128.0 / qr.size as f32).clamp(2.5, 5.5);
            let quiet = 3;
            let total_px = (qr.size + quiet * 2) as f32 * module_px;
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(total_px, total_px), egui::Sense::hover());
            ui.painter().rect_filled(rect, 8.0, egui::Color32::WHITE);
            ui.painter().rect_stroke(
                rect,
                8.0,
                egui::Stroke::new(1.0, p.border_strong),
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
                        ui.painter().rect_filled(cell, 0.0, egui::Color32::BLACK);
                    }
                }
            }
        }
        Err(_) => {
            ui.label(
                RichText::new("QR unavailable")
                    .size(TEXT_CAPTION)
                    .color(p.text_muted),
            );
        }
    }
}

fn render_stack_workbench_card(
    app: &mut DevPanelApp,
    ui: &mut Ui,
    p: &Palette,
    project: &Project,
    wb: &devpanel_core::stack_workbench::StackWorkbenchInfo,
    snap: &devpanel_core::runtime::EngineSnapshot,
) {
    use devpanel_core::stack_workbench::BadgeTone;

    let matching_svcs: Vec<&devpanel_core::models::ServiceConfig> = project
        .services
        .iter()
        .filter(|s| {
            s.stack
                .as_ref()
                .is_some_and(|st| wb.matched_stacks.contains(st))
        })
        .collect();
    let primary_svc = matching_svcs
        .iter()
        .find(|s| s.port.is_some())
        .or_else(|| matching_svcs.first())
        .copied()
        .cloned();
    let primary_status = primary_svc
        .as_ref()
        .and_then(|s| snap.statuses.get(&s.id))
        .cloned();
    let active_port = primary_status
        .as_ref()
        .and_then(|st| st.active_port)
        .or_else(|| primary_svc.as_ref().and_then(|s| s.port))
        .or(wb.default_port);

    let match_ids: std::collections::BTreeSet<&str> =
        matching_svcs.iter().map(|s| s.id.as_str()).collect();
    let scoped_logs: Vec<_> = app
        .workbench_logs
        .iter()
        .filter(|e| match_ids.contains(e.service_id.as_str()))
        .cloned()
        .collect();
    let live_urls = devpanel_core::stack_workbench::extract_live_urls(&scoped_logs);

    let lan_ip = snap.lan_ip.clone();
    let lan_active = primary_status.as_ref().is_some_and(|st| st.lan_active);
    let active_url = if lan_active {
        primary_status
            .as_ref()
            .and_then(|st| st.active_url.clone())
            .or_else(|| {
                active_port
                    .zip(lan_ip.as_deref())
                    .map(|(port, ip)| format!("http://{ip}:{port}"))
            })
    } else {
        live_urls
            .network_url
            .clone()
            .or_else(|| live_urls.local_url.clone())
            .or_else(|| primary_status.as_ref().and_then(|st| st.active_url.clone()))
            .or_else(|| active_port.map(|port| format!("http://127.0.0.1:{port}")))
    };

    let missing_stack = !project.detected_stacks.contains(&wb.primary_stack);
    let missing_port =
        wb.default_port.is_some() && primary_svc.as_ref().is_some_and(|s| s.port.is_none());
    let missing_actions: Vec<&String> = wb
        .recommended_action_names
        .iter()
        .filter(|name| {
            !project
                .custom_actions
                .iter()
                .any(|a| a.name.eq_ignore_ascii_case(name))
        })
        .collect();
    let needs_upgrade = missing_stack || missing_port || !missing_actions.is_empty();

    let is_loopback = active_url
        .as_deref()
        .is_some_and(|u| u.contains("127.0.0.1") || u.contains("localhost"));

    card(p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(&wb.title)
                    .size(TEXT_SECTION)
                    .strong()
                    .color(p.text_primary),
            );
            for badge in &wb.badges {
                let color = match badge.tone {
                    BadgeTone::Accent => p.accent,
                    BadgeTone::Info => p.info,
                    BadgeTone::Ok => p.ok,
                    BadgeTone::Warn => p.warn,
                    BadgeTone::Muted => p.text_muted,
                };
                status_badge(ui, Icon::Layers, &badge.label, color);
            }
            if wb.is_docker_compose {
                if snap.docker.any_daemon_ready {
                    status_badge(ui, Icon::Check, "Docker Ready", p.ok);
                } else {
                    status_badge(ui, Icon::Alert, "Docker Stopped", p.warn);
                }
            }
        });
        ui.label(
            RichText::new(&wb.subtitle)
                .size(TEXT_CAPTION)
                .color(p.text_muted),
        );

        if needs_upgrade {
            ui.add_space(SPACE_XS);
            tinted_banner(p.warn).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    draw_icon(ui, Icon::Info, 14.0, p.warn);
                    let detail = if !missing_actions.is_empty() {
                        format!(
                            "Upgrade available: add {} recommended {} action(s){}.",
                            missing_actions.len(),
                            wb.primary_stack.display_name(),
                            if missing_port { " and default port" } else { "" }
                        )
                    } else if missing_port {
                        format!(
                            "Upgrade available: fill default port and refresh {} classification.",
                            wb.primary_stack.display_name()
                        )
                    } else {
                        format!(
                            "Upgrade available: refresh project classification to {}.",
                            wb.primary_stack.display_name()
                        )
                    };
                    ui.label(
                        RichText::new(detail)
                            .size(TEXT_META)
                            .color(p.text_secondary),
                    );
                    if primary_button(
                        ui,
                        p,
                        Some(Icon::Refresh),
                        &format!("Upgrade {} Setup", wb.primary_stack.display_name()),
                    )
                    .clicked()
                    {
                        app.expo_info_cache.remove(&project.id);
                        app.workbench_cache.remove(&project.id);
                        let _ = app.engine.send(EngineCommand::RedetectProject {
                            project_id: project.id.clone(),
                        });
                    }
                });
            });
        }

        ui.add_space(SPACE_SM);
        let draw_details = |ui: &mut Ui, app: &mut DevPanelApp| {
            ui.vertical(|ui| {
                if let Some(ref url) = active_url {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(url)
                                    .monospace()
                                    .strong()
                                    .size(TEXT_BODY)
                                    .color(p.text_primary),
                            )
                            .truncate(),
                        )
                        .on_hover_text(url);
                        if lan_active {
                            status_badge(ui, Icon::QrCode, "LAN Exposed", p.ok);
                        } else if live_urls.network_url.is_some() || live_urls.local_url.is_some() {
                            status_badge(ui, Icon::Check, "Live URL", p.ok);
                        }
                    });
                    if is_loopback && primary_svc.as_ref().is_some_and(|s| s.port.is_some()) {
                        ui.label(
                            RichText::new(
                                "Localhost URL — click 'Expose LAN QR' below to share with a phone on the same Wi-Fi.",
                            )
                            .size(TEXT_CAPTION)
                            .color(p.warn),
                        );
                    }
                } else {
                    ui.label(
                        RichText::new("No HTTP port detected yet.")
                            .size(TEXT_META)
                            .color(p.text_muted),
                    );
                }

                for warning in &wb.warnings {
                    ui.horizontal_wrapped(|ui| {
                        draw_icon(ui, Icon::Alert, 13.0, p.warn);
                        ui.label(RichText::new(warning).size(TEXT_CAPTION).color(p.warn));
                    });
                }

                for note in &wb.notes {
                    ui.label(
                        RichText::new(note)
                            .size(TEXT_CAPTION)
                            .color(p.text_muted),
                    );
                }

                ui.add_space(SPACE_SM);
                ui.horizontal_wrapped(|ui| {
                    if let Some(ref url) = active_url {
                        let copy_key = format!("wb_copy_{}_{}", project.id, wb.id);
                        let c_lbl = if app.is_recently_copied(&copy_key) {
                            "Copied!"
                        } else {
                            "Copy URL"
                        };
                        if secondary_button(ui, p, Some(Icon::Copy), c_lbl).clicked() {
                            app.copy_with_feedback(
                                ui.ctx(),
                                &copy_key,
                                url.clone(),
                                "Copied URL to clipboard.",
                            );
                        }
                        if secondary_button(ui, p, Some(Icon::ExternalLink), "Open Browser")
                            .clicked()
                            && let Err(e) = devpanel_core::macos_native::open_url(url)
                        {
                            app.push_toast(e.to_string(), true);
                        }
                    }
                    if let Some(ref health) = wb.health_url {
                        let effective_health = match (wb.default_port, primary_status.as_ref().and_then(|s| s.active_port)) {
                            (Some(def_p), Some(act_p)) if act_p != def_p => {
                                devpanel_core::system::rewrite_url_port(health, def_p, act_p)
                            }
                            _ => health.clone(),
                        };
                        if secondary_button(ui, p, Some(Icon::Activity), "Health Check")
                            .on_hover_text(&effective_health)
                            .clicked()
                            && let Err(e) = devpanel_core::macos_native::open_url(&effective_health)
                        {
                            app.push_toast(e.to_string(), true);
                        }
                    }
                    if let Some(ref docs) = wb.docs_url {
                        let effective_docs = match (wb.default_port, primary_status.as_ref().and_then(|s| s.active_port)) {
                            (Some(def_p), Some(act_p)) if act_p != def_p => {
                                devpanel_core::system::rewrite_url_port(docs, def_p, act_p)
                            }
                            _ => docs.clone(),
                        };
                        if secondary_button(ui, p, Some(Icon::ExternalLink), "API Docs")
                            .on_hover_text(&effective_docs)
                            .clicked()
                            && let Err(e) = devpanel_core::macos_native::open_url(&effective_docs)
                        {
                            app.push_toast(e.to_string(), true);
                        }
                    }
                    if wb.is_docker_compose
                        && !snap.docker.any_daemon_ready
                        && secondary_button(ui, p, Some(Icon::Refresh), "Re-check Docker").clicked()
                    {
                        let _ = app.engine.send(EngineCommand::RefreshDocker);
                    }
                    if let Some(ref svc) = primary_svc {
                        if secondary_button(ui, p, Some(Icon::Logs), "Logs").clicked() {
                            if app.drawer_service_id.as_deref() != Some(svc.id.as_str()) {
                                app.drawer_logs.clear();
                            }
                            app.drawer_open = true;
                            app.drawer_tab = DrawerTab::ServiceLogs;
                            app.drawer_service_id = Some(svc.id.clone());
                        }
                        if let Some(port) = st_active_or_svc_port(primary_status.as_ref(), svc) {
                            if lan_active {
                                if secondary_button(ui, p, Some(Icon::Shield), "Restore Local")
                                    .clicked()
                                {
                                    let _ = app.engine.send(
                                        EngineCommand::RestoreLocalhostForService {
                                            service_id: svc.id.clone(),
                                        },
                                    );
                                }
                            } else if primary_button(ui, p, Some(Icon::QrCode), "Expose LAN QR")
                                .clicked()
                            {
                                app.lan_modal = Some(LanConfirmState {
                                    service_id: svc.id.clone(),
                                    service_name: svc.name.clone(),
                                    port,
                                    lan_ip: lan_ip
                                        .clone()
                                        .unwrap_or_else(|| "unavailable".into()),
                                    active_plan: None,
                                    qr: None,
                                });
                            }
                        }
                    }
                });
            });
        };
        if ui.available_width() < 560.0 {
            if let Some(ref url) = active_url {
                draw_qr_matrix(ui, p, url);
                ui.add_space(SPACE_SM);
            }
            draw_details(ui, app);
        } else {
            ui.horizontal_top(|ui| {
                if let Some(ref url) = active_url {
                    draw_qr_matrix(ui, p, url);
                    ui.add_space(SPACE_MD);
                }
                draw_details(ui, app);
            });
        }
    });
}

fn st_active_or_svc_port(
    st: Option<&ServiceRuntimeStatus>,
    svc: &devpanel_core::models::ServiceConfig,
) -> Option<u16> {
    st.and_then(|s| s.active_port).or(svc.port)
}

fn render_expo_dev_card(
    app: &mut DevPanelApp,
    ui: &mut Ui,
    p: &Palette,
    project: &Project,
    info: &devpanel_core::expo::ExpoProjectInfo,
    snap: &devpanel_core::runtime::EngineSnapshot,
) {
    let metro_svc = project
        .services
        .iter()
        .find(|s| {
            s.stack
                .as_ref()
                .is_some_and(devpanel_core::models::StackKind::is_mobile_metro)
                || s.name.contains("start")
                || s.args.iter().any(|a| a == "start")
        })
        .cloned();
    let metro_status = metro_svc
        .as_ref()
        .and_then(|s| snap.statuses.get(&s.id))
        .cloned();
    let is_running = metro_status
        .as_ref()
        .is_some_and(|st| st.lifecycle.is_active());
    let port = metro_status
        .as_ref()
        .and_then(|st| st.active_port)
        .or_else(|| metro_svc.as_ref().and_then(|s| s.port))
        .unwrap_or(8081);
    let needs_upgrade = !project
        .detected_stacks
        .iter()
        .any(devpanel_core::models::StackKind::is_mobile_metro)
        || metro_svc.as_ref().is_some_and(|s| s.port.is_none());

    let svc_logs: Vec<_> = metro_svc
        .as_ref()
        .map(|s| {
            app.workbench_logs
                .iter()
                .filter(|e| e.service_id == s.id)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let parsed = devpanel_core::expo::extract_metro_urls(&svc_logs);
    let lan_ip = snap.lan_ip.clone();
    let expo_qr_url = parsed
        .tunnel_url
        .clone()
        .or(parsed.expo_url.clone())
        .or_else(|| {
            metro_status
                .as_ref()
                .and_then(|st| st.active_url.clone())
                .filter(|u| u.starts_with("exp://") || u.starts_with("exp+"))
        })
        .or_else(|| lan_ip.as_deref().map(|ip| info.expo_go_lan_url(ip, port)))
        .unwrap_or_else(|| info.expo_go_local_url(port));
    let http_url = parsed
        .web_url
        .clone()
        .or(parsed.http_url.clone())
        .or_else(|| lan_ip.as_deref().map(|ip| format!("http://{ip}:{port}")))
        .unwrap_or_else(|| format!("http://localhost:{port}"));
    let active_qr_url = if app.expo_qr_show_http {
        http_url.clone()
    } else {
        expo_qr_url.clone()
    };
    let is_loopback_qr = active_qr_url.contains("127.0.0.1") || active_qr_url.contains("localhost");

    card(p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(if info.is_expo {
                    "Expo / Metro Mobile Dev"
                } else {
                    "React Native Metro Dev"
                })
                .size(TEXT_SECTION)
                .strong()
                .color(p.text_primary),
            );
            if let Some(ref sdk) = info.sdk_version {
                status_badge(ui, Icon::Layers, &format!("Expo {sdk}"), p.accent);
            }
            if let Some(ref rnv) = info.react_native_version {
                status_badge(ui, Icon::Cpu, &format!("RN {rnv}"), p.info);
            }
            if info.has_expo_router {
                status_badge(ui, Icon::ExternalLink, "expo-router", p.text_muted);
            }
            if info.has_dev_client {
                status_badge(ui, Icon::Wrench, "expo-dev-client", p.warn);
            }
            if info.has_metro_config {
                status_badge(ui, Icon::Settings, "metro.config", p.text_muted);
            }
            if info.has_maestro {
                status_badge(ui, Icon::Check, "Maestro E2E", p.info);
            }
            if info.new_arch_enabled == Some(true) {
                status_badge(ui, Icon::Sparkle, "New Arch", p.ok);
            }
            if info.has_eas_json {
                let eas_lbl = if info.eas_profiles.is_empty() {
                    "EAS".to_string()
                } else {
                    format!("EAS: {}", info.eas_profiles.join("/"))
                };
                status_badge(ui, Icon::Shield, &eas_lbl, p.text_muted);
            }
            if info.has_ios_dir {
                status_badge(ui, Icon::Monitor, "ios/", p.text_muted);
            }
            if info.has_android_dir {
                status_badge(ui, Icon::HardDrive, "android/", p.text_muted);
            }
            status_badge(ui, Icon::Ports, &format!(":{port}"), p.info);
        });

        if needs_upgrade {
            ui.add_space(SPACE_XS);
            tinted_banner(p.warn).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    draw_icon(ui, Icon::Info, 14.0, p.warn);
                    ui.label(
                        RichText::new(
                            "This project was registered as generic Node.js. Upgrade to add port 8081, Expo QR mode, iOS/Android, Clear Cache, Tunnel, and Doctor actions.",
                        )
                        .size(TEXT_META)
                        .color(p.text_secondary),
                    );
                    if primary_button(ui, p, Some(Icon::Refresh), "Upgrade to Expo Setup").clicked()
                    {
                        app.expo_info_cache.remove(&project.id);
                        app.workbench_cache.remove(&project.id);
                        let _ = app.engine.send(EngineCommand::RedetectProject {
                            project_id: project.id.clone(),
                        });
                    }
                });
            });
        }

        ui.add_space(SPACE_SM);
        let copy_key = format!("expo_qr_copy_{}", project.id);
        let draw_expo_details = |ui: &mut Ui, app: &mut DevPanelApp| {
            ui.vertical(|ui| {
                ui.horizontal_wrapped(|ui| {
                    segmented_tabs(
                        ui,
                        p,
                        &mut app.expo_qr_show_http,
                        &[
                            (false, Icon::QrCode, "Expo Go (exp://)"),
                            (true, Icon::ExternalLink, "Metro HTTP"),
                        ],
                    );
                    if parsed.tunnel_url.is_some() {
                        status_badge(ui, Icon::Check, "Live Tunnel URL", p.ok);
                    } else if parsed.expo_url.is_some() {
                        status_badge(ui, Icon::Check, "Live Metro URL", p.ok);
                    }
                });
                ui.add_space(SPACE_XS);
                ui.add(
                    egui::Label::new(
                        RichText::new(&active_qr_url)
                            .monospace()
                            .strong()
                            .size(TEXT_BODY)
                            .color(p.text_primary),
                    )
                    .truncate(),
                )
                .on_hover_text(&active_qr_url);
                let hint = if is_loopback_qr && !app.expo_qr_show_http {
                    "Showing localhost URL — click 'Expose LAN QR' below so a physical phone can connect."
                } else if info.is_expo {
                    "Scan with Camera (iOS) or Expo Go (Android) while on the same Wi-Fi network."
                } else {
                    "Connect your device on the same Wi-Fi or use Simulator/Emulator below."
                };
                ui.label(
                    RichText::new(hint)
                        .size(TEXT_CAPTION)
                        .color(if is_loopback_qr && !app.expo_qr_show_http {
                            p.warn
                        } else {
                            p.text_muted
                        }),
                );
                if let Some(ref scheme) = info.scheme {
                    ui.label(
                        RichText::new(format!("Deep-link scheme: {scheme}://"))
                            .monospace()
                            .size(TEXT_CAPTION)
                            .color(p.text_muted),
                    );
                }
                ui.add_space(SPACE_SM);
                ui.horizontal_wrapped(|ui| {
                    let c_lbl = if app.is_recently_copied(&copy_key) {
                        "Copied!"
                    } else {
                        "Copy URL"
                    };
                    if secondary_button(ui, p, Some(Icon::Copy), c_lbl).clicked() {
                        app.copy_with_feedback(
                            ui.ctx(),
                            &copy_key,
                            active_qr_url.clone(),
                            "Copied Expo/Metro URL.",
                        );
                    }
                    if is_running
                        && secondary_button(ui, p, Some(Icon::Restart), "Reload App").clicked()
                    {
                        let tx = app.bg_toast_tx.clone();
                        std::thread::spawn(move || match devpanel_core::expo::metro_http_reload(port) {
                            Ok(()) => {
                                let _ = tx.send(("Sent reload signal to Metro.".into(), false));
                            }
                            Err(e) => {
                                let _ = tx.send((e.to_string(), true));
                            }
                        });
                    }
                    if is_running
                        && secondary_button(ui, p, Some(Icon::Activity), "Check Metro")
                            .on_hover_text("Probe official Metro /status and /json/list endpoints")
                            .clicked()
                    {
                        let tx = app.bg_toast_tx.clone();
                        std::thread::spawn(move || {
                            match devpanel_core::expo::metro_probe_status(port) {
                                Ok(st) if st.running => {
                                    let _ = tx.send((
                                        format!(
                                            "Metro healthy (packager-status:running) · {} connected target(s).",
                                            st.connected_targets
                                        ),
                                        false,
                                    ));
                                }
                                Ok(st) => {
                                    let _ = tx.send((
                                        format!("Metro responded unexpectedly: {}", st.raw_status),
                                        true,
                                    ));
                                }
                                Err(e) => {
                                    let _ = tx.send((e.to_string(), true));
                                }
                            }
                        });
                    }
                    if secondary_button(ui, p, Some(Icon::Monitor), "iOS Simulator").clicked() {
                        let sim_url = info.expo_go_local_url(port);
                        let tx = app.bg_toast_tx.clone();
                        std::thread::spawn(move || {
                            match devpanel_core::expo::open_expo_in_ios_simulator(&sim_url) {
                                Ok(()) => {
                                    let _ = tx.send(("Opened in iOS Simulator.".into(), false));
                                }
                                Err(e) => {
                                    let _ = tx.send((e.to_string(), true));
                                }
                            }
                        });
                    }
                    if secondary_button(ui, p, Some(Icon::HardDrive), "Android Emulator").clicked()
                    {
                        let emu_url = info.expo_go_local_url(port);
                        let tx = app.bg_toast_tx.clone();
                        std::thread::spawn(move || {
                            match devpanel_core::expo::open_expo_in_android_emulator(port, &emu_url)
                            {
                                Ok(()) => {
                                    let _ = tx.send((
                                        "Opened in Android Emulator (adb reverse set).".into(),
                                        false,
                                    ));
                                }
                                Err(e) => {
                                    let _ = tx.send((e.to_string(), true));
                                }
                            }
                        });
                    }
                    if secondary_button(ui, p, Some(Icon::ExternalLink), "Open Metro").clicked()
                        && let Err(e) = devpanel_core::macos_native::open_url(&http_url)
                    {
                        app.push_toast(e.to_string(), true);
                    }
                    if let Some(ref svc) = metro_svc {
                        if secondary_button(ui, p, Some(Icon::Logs), "Metro Logs").clicked() {
                            if app.drawer_service_id.as_deref() != Some(svc.id.as_str()) {
                                app.drawer_logs.clear();
                            }
                            app.drawer_open = true;
                            app.drawer_tab = DrawerTab::ServiceLogs;
                            app.drawer_service_id = Some(svc.id.clone());
                        }
                        if metro_status.as_ref().is_some_and(|st| st.lan_active) {
                            if secondary_button(ui, p, Some(Icon::Shield), "Restore Local")
                                .clicked()
                            {
                                let _ =
                                    app.engine.send(EngineCommand::RestoreLocalhostForService {
                                        service_id: svc.id.clone(),
                                    });
                            }
                        } else if primary_button(ui, p, Some(Icon::QrCode), "Expose LAN QR")
                            .clicked()
                        {
                            app.lan_modal = Some(LanConfirmState {
                                service_id: svc.id.clone(),
                                service_name: svc.name.clone(),
                                port,
                                lan_ip: lan_ip.clone().unwrap_or_else(|| "unavailable".into()),
                                active_plan: None,
                                qr: None,
                            });
                        }
                    }
                });
            });
        };
        if ui.available_width() < 560.0 {
            draw_qr_matrix(ui, p, &active_qr_url);
            ui.add_space(SPACE_SM);
            draw_expo_details(ui, app);
        } else {
            ui.horizontal_top(|ui| {
                draw_qr_matrix(ui, p, &active_qr_url);
                ui.add_space(SPACE_MD);
                draw_expo_details(ui, app);
            });
        }
    });
}

pub fn render_service_row(
    app: &mut DevPanelApp,
    ui: &mut Ui,
    p: &Palette,
    project: &Project,
    svc: &devpanel_core::models::ServiceConfig,
    st: &ServiceRuntimeStatus,
    snap: &devpanel_core::runtime::EngineSnapshot,
) {
    let (badge_icon, badge_label, badge_color) = lifecycle_badge_info(&st.lifecycle, p);
    let unapproved = !svc.approval.approved;

    let row_card = card(p).show(ui, |ui| {
        let render_info = |ui: &mut Ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&svc.name)
                        .size(TEXT_SECTION)
                        .strong()
                        .color(p.text_primary),
                );
                status_badge(ui, badge_icon, badge_label, badge_color);
                if let Some(ref stack) = svc.stack {
                    status_badge(ui, Icon::Layers, stack.display_name(), p.accent);
                }
                if let Some(port) = svc.port {
                    if let Some(active) = st.active_port
                        && active != port
                    {
                        status_badge(
                            ui,
                            Icon::Ports,
                            &format!("Auto :{active} (was :{port})"),
                            p.warn,
                        );
                    } else {
                        status_badge(ui, Icon::Ports, &format!(":{port}"), p.info);
                    }
                } else if let Some(active) = st.active_port {
                    status_badge(ui, Icon::Ports, &format!(":{active}"), p.info);
                }
                if st.lan_active {
                    status_badge(ui, Icon::QrCode, "LAN Exposed", p.warn);
                }
                if let Some(healthy) = st.probe_healthy {
                    status_badge(
                        ui,
                        if healthy { Icon::Check } else { Icon::Alert },
                        if healthy { "Healthy" } else { "Probe Failing" },
                        if healthy { p.ok } else { p.err },
                    );
                }
            });
            ui.horizontal_wrapped(|ui| {
                let cmd_disp = svc.display_command();
                ui.add(
                    egui::Label::new(
                        RichText::new(&cmd_disp)
                            .monospace()
                            .size(TEXT_META)
                            .color(p.text_secondary),
                    )
                    .truncate(),
                )
                .on_hover_text(cmd_disp);
                if let Some(started) = st.started_at
                    && st.lifecycle.is_active()
                {
                    ui.label(
                        RichText::new(format!("· up {}", format_duration(started)))
                            .size(TEXT_META)
                            .color(p.text_muted),
                    );
                }
                if let Some(ident) = st.identity {
                    ui.label(
                        RichText::new(format!(
                            "· PID {} · CPU {:.1}% · {}",
                            ident.pid,
                            st.cpu_percent,
                            format_bytes(st.rss_bytes)
                        ))
                        .size(TEXT_META)
                        .color(p.text_muted),
                    );
                }
            });
        };
        let render_actions = |ui: &mut Ui, app: &mut DevPanelApp| {
            if st.lifecycle.is_active() {
                if danger_button(ui, p, Some(Icon::Stop), "Stop").clicked() {
                    let _ = app.engine.send(EngineCommand::StopService {
                        service_id: svc.id.clone(),
                    });
                }
                if icon_button(ui, p, Icon::Restart, "Restart service", None).clicked() {
                    let _ = app.engine.send(EngineCommand::RestartService {
                        service_id: svc.id.clone(),
                    });
                }
            } else if unapproved {
                if secondary_button(ui, p, Some(Icon::Shield), "Review & Approve").clicked() {
                    let _ = app.engine.send(EngineCommand::ApproveService {
                        service_id: svc.id.clone(),
                    });
                }
            } else if primary_button(ui, p, Some(Icon::Play), "Start").clicked() {
                let _ = app.engine.send(EngineCommand::StartService {
                    service_id: svc.id.clone(),
                });
            }
            if let Some(url) = st
                .active_url
                .clone()
                .or_else(|| st.active_port.map(|p| format!("http://127.0.0.1:{p}")))
                .or_else(|| svc.browser_url())
                && icon_button(ui, p, Icon::ExternalLink, &format!("Open {url}"), Some(p.info))
                    .clicked()
                && let Err(e) = devpanel_core::macos_native::open_url(&url)
            {
                app.push_toast(e.to_string(), true);
            }
            if let Some(port) = st.active_port.or(svc.port) {
                if st.lan_active {
                    if secondary_button(ui, p, Some(Icon::Shield), "Restore Local").clicked() {
                        let _ = app.engine.send(EngineCommand::RestoreLocalhostForService {
                            service_id: svc.id.clone(),
                        });
                    }
                } else if icon_button(
                    ui,
                    p,
                    Icon::QrCode,
                    "Preview on phone via LAN QR (confirmation required)",
                    None,
                )
                .clicked()
                {
                    app.lan_modal = Some(LanConfirmState {
                        service_id: svc.id.clone(),
                        service_name: svc.name.clone(),
                        port,
                        lan_ip: snap
                            .lan_ip
                            .clone()
                            .unwrap_or_else(|| "unavailable".into()),
                        active_plan: None,
                        qr: None,
                    });
                }
            }
            if icon_button(ui, p, Icon::Logs, "View service logs", None).clicked() {
                if app.drawer_service_id.as_deref() != Some(svc.id.as_str()) {
                    app.drawer_logs.clear();
                }
                app.drawer_open = true;
                app.drawer_tab = DrawerTab::ServiceLogs;
                app.drawer_service_id = Some(svc.id.clone());
            }
            if icon_button(ui, p, Icon::Edit, "Edit service", None).clicked() {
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
                let args_text = svc
                    .args
                    .iter()
                    .map(|a| {
                        if a.contains(' ') || a.contains('\t') {
                            format!("'{}'", a.replace('\'', "'\\''"))
                        } else {
                            a.clone()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                app.service_editor = Some(ServiceEditorState {
                    is_new: false,
                    project_id: project.id.clone(),
                    service_id: svc.id.clone(),
                    name: svc.name.clone(),
                    command: svc.command.clone(),
                    args_text,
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
                    approve_on_save: false,
                    source: svc.source,
                });
            }
            if icon_button(ui, p, Icon::Trash, "Delete service", Some(p.err)).clicked() {
                app.confirm_delete = Some(ConfirmDelete::Service {
                    project_id: project.id.clone(),
                    service_id: svc.id.clone(),
                    name: svc.name.clone(),
                });
            }
        };

        if ui.available_width() >= 760.0 {
            ui.horizontal(|ui| {
                let max_left = (ui.available_width() - 320.0).max(200.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(max_left, 0.0),
                    Layout::top_down(Align::Min),
                    render_info,
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.horizontal_wrapped(|ui| render_actions(ui, app));
                });
            });
        } else {
            render_info(ui);
            ui.add_space(SPACE_XS);
            ui.horizontal_wrapped(|ui| render_actions(ui, app));
        }

        if unapproved {
            ui.add_space(SPACE_XS);
            tinted_banner(p.warn).show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    draw_icon(ui, Icon::Shield, 14.0, p.warn);
                    ui.label(
                        RichText::new(
                            "Detected from repository — click Review & Approve before running this command.",
                        )
                        .size(TEXT_META)
                        .color(p.warn),
                    );
                });
            });
        }

        if let Some(diag) = snap.diagnoses.get(&svc.id) {
            ui.add_space(SPACE_XS);
            error_banner(
                ui,
                p,
                &diag.title,
                &diag.explanation,
                &diag.suggested_fix,
                st.last_error.as_deref(),
                &svc.id,
            );
        } else if let Some(ref err) = st.last_error {
            ui.add_space(SPACE_XS);
            error_banner(
                ui,
                p,
                "Service could not run",
                "The process reported an error or exited unexpectedly.",
                "Open Logs to inspect full output or edit the service command.",
                Some(err),
                &svc.id,
            );
        }
    });
    row_card.response.context_menu(|ui| {
        if st.lifecycle.is_active() {
            if ui.button("Restart Service").clicked() {
                let _ = app.engine.send(EngineCommand::RestartService {
                    service_id: svc.id.clone(),
                });
                ui.close();
            }
            if ui.button("Stop Service").clicked() {
                let _ = app.engine.send(EngineCommand::StopService {
                    service_id: svc.id.clone(),
                });
                ui.close();
            }
        } else if unapproved {
            if ui.button("Review & Approve").clicked() {
                let _ = app.engine.send(EngineCommand::ApproveService {
                    service_id: svc.id.clone(),
                });
                ui.close();
            }
        } else if ui.button("Start Service").clicked() {
            let _ = app.engine.send(EngineCommand::StartService {
                service_id: svc.id.clone(),
            });
            ui.close();
        }
        ui.separator();
        if let Some(url) = st.active_url.clone().or_else(|| svc.browser_url())
            && ui.button("Open in Browser").clicked()
        {
            if let Err(e) = devpanel_core::macos_native::open_url(&url) {
                app.push_toast(e.to_string(), true);
            }
            ui.close();
        }
        if ui.button("View Logs").clicked() {
            app.drawer_open = true;
            app.drawer_tab = DrawerTab::ServiceLogs;
            app.drawer_service_id = Some(svc.id.clone());
            ui.close();
        }
        if ui.button("Reveal Folder in File Explorer").clicked() {
            app.explorer.navigate_to(svc.cwd.clone());
            app.active_view = NavView::Files;
            ui.close();
        }
        if ui.button("Reveal in Finder").clicked() {
            if let Err(e) = devpanel_core::macos_native::reveal_in_finder(&svc.cwd) {
                app.push_toast(e.to_string(), true);
            }
            ui.close();
        }
        if ui.button("Open in Terminal").clicked() {
            if let Err(e) = devpanel_core::macos_native::open_in_terminal(&svc.cwd) {
                app.push_toast(e.to_string(), true);
            }
            ui.close();
        }
    });
}

fn render_projects_discover(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    card(p).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            draw_icon(ui, Icon::Shield, 18.0, p.info);
            section_header(
                ui,
                p,
                "Private, In-Memory Project Discovery",
                Some("Raw shell history is never saved to disk. Secrets are redacted and destructive commands are blocked."),
            );
        });
        ui.add_space(SPACE_SM);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut app.history_zsh, "Zsh (~/.zsh_history)");
            ui.checkbox(&mut app.history_bash, "Bash (~/.bash_history)");
            ui.checkbox(&mut app.history_sessions, "Terminal Sessions");
            ui.checkbox(&mut app.history_filter_verified_only, "Verified projects only");
        });
        ui.add_space(SPACE_SM);
        ui.horizontal_wrapped(|ui| {
            let scan_lbl = if app.history_report.is_some() {
                "Re-scan Shell History"
            } else {
                "Consent & Scan History"
            };
            if primary_button(ui, p, Some(Icon::Search), scan_lbl).clicked() {
                app.set_busy("Scanning history in memory…");
                let _ = app.engine.send(EngineCommand::ScanHistory {
                    include_zsh: app.history_zsh,
                    include_bash: app.history_bash,
                    include_terminal_sessions: app.history_sessions,
                    explicit_consent: true,
                });
            }
            if secondary_button(ui, p, Some(Icon::Folder), "Scan a Folder…").clicked() {
                app.open_folder_picker_scan();
            }
        });
    });

    ui.add_space(SPACE_MD);

    let has_any = app.history_report.is_some() || !app.folder_scan_results.is_empty();
    if !has_any {
        empty_state(
            ui,
            p,
            Icon::Search,
            "Ready to discover your projects",
            "Choose a workspace folder to scan, or explicitly opt in to scan shell history in memory.",
            p.info,
            |_| {},
        );
        return;
    }

    if let Some(report) = app.history_report.clone() {
        let filtered: Vec<_> = report
            .projects
            .iter()
            .filter(|d| {
                !app.history_filter_verified_only || d.confidence == ConfidenceClass::Verified
            })
            .collect();
        section_header(
            ui,
            p,
            &format!("History Candidates ({})", filtered.len()),
            Some(&format!(
                "Parsed {} entries · {} blocked · {} redacted",
                report.total_entries_parsed,
                report.blocked_commands_count,
                report.redacted_commands_count
            )),
        );
        ui.add_space(SPACE_XS);
        if filtered.is_empty() {
            empty_state(
                ui,
                p,
                Icon::Search,
                "No matching history candidates",
                "Try disabling 'Verified projects only' or scanning a workspace folder directly.",
                p.text_muted,
                |_| {},
            );
        } else {
            for disc in filtered {
                render_discovered_item(app, ui, p, disc);
            }
        }
    }

    if !app.folder_scan_results.is_empty() {
        ui.add_space(SPACE_MD);
        section_header(
            ui,
            p,
            &format!("Folder Scan Results ({})", app.folder_scan_results.len()),
            None,
        );
        ui.add_space(SPACE_XS);
        let items = app.folder_scan_results.clone();
        for disc in &items {
            render_discovered_item(app, ui, p, disc);
        }
    }
}

fn render_discovered_item(
    app: &mut DevPanelApp,
    ui: &mut Ui,
    p: &Palette,
    disc: &devpanel_core::history::DiscoveredProject,
) {
    card(p).show(ui, |ui| {
        let render_disc_info = |ui: &mut Ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&disc.name).strong().size(TEXT_SECTION));
                let verified = disc.confidence == ConfidenceClass::Verified;
                status_badge(
                    ui,
                    if verified { Icon::Check } else { Icon::Alert },
                    if verified { "Verified" } else { "Uncertain" },
                    if verified { p.ok } else { p.warn },
                );
                if disc.already_added {
                    status_badge(ui, Icon::Info, "Already Added", p.text_muted);
                }
            });
            let meta = format!("{} · {}", disc.path.display(), disc.marker_summary);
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
        };
        if ui.available_width() >= 540.0 {
            ui.horizontal(|ui| {
                let max_left = (ui.available_width() - 120.0).max(180.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(max_left, 0.0),
                    Layout::top_down(Align::Min),
                    render_disc_info,
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !disc.already_added
                        && primary_button(ui, p, Some(Icon::Plus), "Import").clicked()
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
        } else {
            render_disc_info(ui);
            if !disc.already_added {
                ui.add_space(SPACE_XS);
                if primary_button(ui, p, Some(Icon::Plus), "Import").clicked() {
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
            }
        }

        if !disc.suggested_commands.is_empty() {
            ui.add_space(SPACE_XS);
            let entry = app
                .selected_history_cmds
                .entry(disc.id.clone())
                .or_default();
            for cmd in &disc.suggested_commands {
                ui.horizontal(|ui| {
                    if cmd.blocked {
                        status_badge(ui, Icon::Alert, "Blocked", p.err);
                        ui.add(
                            egui::Label::new(
                                RichText::new(&cmd.redacted_command)
                                    .monospace()
                                    .size(TEXT_META)
                                    .color(p.err),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&cmd.redacted_command);
                    } else {
                        let mut checked = entry.contains(&cmd.id);
                        if ui
                            .checkbox(&mut checked, "")
                            .on_hover_text(&cmd.redacted_command)
                            .changed()
                        {
                            if checked {
                                entry.insert(cmd.id.clone());
                            } else {
                                entry.remove(&cmd.id);
                            }
                        }
                        ui.add(
                            egui::Label::new(
                                RichText::new(&cmd.redacted_command)
                                    .monospace()
                                    .size(TEXT_META)
                                    .color(p.text_secondary),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&cmd.redacted_command);
                    }
                });
            }
        }
    });
    ui.add_space(SPACE_SM);
}
