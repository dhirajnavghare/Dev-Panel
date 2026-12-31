use crate::app::{
    ConflictModalState, DevPanelApp, ServiceFilterMode, ServicesTab, SystemServiceEditorState,
};
use crate::design_system::{
    Icon, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_META, TEXT_MONO,
    TEXT_SECTION, card, danger_button, draw_icon, empty_state, filter_chip, header_with_actions,
    icon_button, primary_button, search_field, secondary_button, segmented_tabs, status_badge,
    sys_badge_info, tinted_banner,
};
use crate::theme::{Palette, spans_to_layout_job};
use crate::views_overview::render_service_row;
use devpanel_core::models::{LogStream, ServiceLifecycle, ServiceRuntimeStatus, SystemServiceKind};
use devpanel_core::runtime::EngineCommand;
use egui::{Align, CornerRadius, Layout, Margin, RichText, Ui};

// =========================================================================
// C. SERVICES HUB (Project Services | System & Docker | Live Logs)
// =========================================================================

pub fn render_services(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    ui.horizontal(|ui| {
        let prev = app.services_tab;
        segmented_tabs(
            ui,
            p,
            &mut app.services_tab,
            &[
                (
                    ServicesTab::ProjectServices,
                    Icon::Services,
                    "Project Services",
                ),
                (ServicesTab::SystemAndDocker, Icon::Cpu, "System & Docker"),
                (ServicesTab::LiveLogs, Icon::Logs, "Live Logs"),
            ],
        );
        if app.services_tab != prev && app.services_tab == ServicesTab::LiveLogs {
            app.fetch_merged_logs_now();
        }
    });

    ui.add_space(SPACE_LG);

    match app.services_tab {
        ServicesTab::ProjectServices => render_all_project_services(app, ui, p),
        ServicesTab::SystemAndDocker => render_system_and_docker(app, ui, p),
        ServicesTab::LiveLogs => render_live_logs(app, ui, p),
    }
}

fn render_all_project_services(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    let Some(snap) = app.snap.clone() else {
        return;
    };

    let all_pairs: Vec<_> = snap
        .projects
        .iter()
        .flat_map(|pr| pr.services.iter().map(move |sv| (pr, sv)))
        .collect();

    if all_pairs.is_empty() {
        empty_state(
            ui,
            p,
            Icon::Services,
            "No project services yet",
            "Add a project folder and DevPanel will discover your dev servers, queues, and Compose services.",
            p.accent,
            |ui| {
                if primary_button(ui, p, Some(Icon::Plus), "Add Project Folder").clicked() {
                    app.open_folder_picker_add_project();
                }
            },
        );
        return;
    }

    // Search + status filter bar
    ui.horizontal_wrapped(|ui| {
        search_field(
            ui,
            p,
            &mut app.service_search,
            "Filter services or ports…",
            260.0,
        );
        segmented_tabs(
            ui,
            p,
            &mut app.service_status_filter,
            &[
                (ServiceFilterMode::All, Icon::Layers, "All"),
                (ServiceFilterMode::Running, Icon::Dot, "Running"),
                (ServiceFilterMode::NeedsAttention, Icon::Alert, "Attention"),
                (ServiceFilterMode::Stopped, Icon::Ring, "Stopped"),
            ],
        );
    });

    ui.add_space(SPACE_MD);

    let needle = app.service_search.to_lowercase();
    let mut shown = 0usize;
    let mut last_proj_id: Option<&str> = None;
    for (proj, svc) in all_pairs {
        let st = snap
            .statuses
            .get(&svc.id)
            .cloned()
            .unwrap_or_else(|| ServiceRuntimeStatus::stopped(&svc.id));
        let matches_filter = match app.service_status_filter {
            ServiceFilterMode::All => true,
            ServiceFilterMode::Running => st.lifecycle.is_active(),
            ServiceFilterMode::NeedsAttention => {
                !svc.approval.approved
                    || matches!(
                        st.lifecycle,
                        ServiceLifecycle::Crashed
                            | ServiceLifecycle::Failed
                            | ServiceLifecycle::PortConflict
                            | ServiceLifecycle::BlockedByDependency
                    )
            }
            ServiceFilterMode::Stopped => !st.lifecycle.is_active(),
        };
        let matches_text = needle.is_empty()
            || svc.name.to_lowercase().contains(&needle)
            || proj.name.to_lowercase().contains(&needle)
            || svc
                .port
                .is_some_and(|prt| prt.to_string().contains(&needle));
        if !matches_filter || !matches_text {
            continue;
        }
        shown += 1;
        if last_proj_id != Some(proj.id.as_str()) {
            if last_proj_id.is_some() {
                ui.add_space(SPACE_SM);
            }
            ui.horizontal(|ui| {
                draw_icon(ui, Icon::Folder, 12.5, p.text_muted);
                ui.label(
                    RichText::new(&proj.name)
                        .size(TEXT_META)
                        .strong()
                        .color(p.text_muted),
                );
            });
            ui.add_space(2.0);
            last_proj_id = Some(proj.id.as_str());
        }
        render_service_row(app, ui, p, proj, svc, &st, &snap);
        ui.add_space(SPACE_XS + 2.0);
    }

    if shown == 0 {
        empty_state(
            ui,
            p,
            Icon::Check,
            "Nothing matches this filter",
            "Try switching back to All services or clearing your search.",
            p.ok,
            |ui| {
                if secondary_button(ui, p, None, "Show All Services").clicked() {
                    app.service_search.clear();
                    app.service_status_filter = ServiceFilterMode::All;
                }
            },
        );
    }
}

fn render_system_and_docker(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    let Some(snap) = app.snap.clone() else {
        return;
    };

    // Docker card
    card(p).show(ui, |ui| {
        header_with_actions(
            ui,
            p,
            "Docker & Containers",
            snap.docker.active_context.as_deref(),
            420.0,
            |ui| {
                status_badge(
                    ui,
                    if snap.docker.any_daemon_ready {
                        Icon::Dot
                    } else {
                        Icon::Alert
                    },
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
                if secondary_button(ui, p, Some(Icon::Refresh), "Re-check").clicked() {
                    let _ = app.engine.send(EngineCommand::RefreshDocker);
                }
            },
        );

        if let Some(ref warn) = snap.docker.summary_warning {
            ui.add_space(SPACE_SM);
            tinted_banner(p.warn).show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    draw_icon(ui, Icon::Info, 14.0, p.warn);
                    ui.label(RichText::new(warn).size(TEXT_META).color(p.text_secondary));
                });
            });
        }

        if !snap.docker.runtimes.is_empty() {
            ui.add_space(SPACE_SM);
            for rt in &snap.docker.runtimes {
                ui.horizontal_wrapped(|ui| {
                    draw_icon(
                        ui,
                        if rt.daemon_responding {
                            Icon::Dot
                        } else {
                            Icon::Ring
                        },
                        11.0,
                        if rt.daemon_responding {
                            p.ok
                        } else {
                            p.text_muted
                        },
                    );
                    ui.label(RichText::new(&rt.label).strong().size(TEXT_BODY));
                    if rt.is_active_context {
                        status_badge(ui, Icon::Check, "Active", p.info);
                    }
                    let sock = rt.socket_path.to_string_lossy();
                    ui.add(
                        egui::Label::new(
                            RichText::new(sock.as_ref())
                                .monospace()
                                .size(TEXT_CAPTION)
                                .color(p.text_muted),
                        )
                        .truncate(),
                    )
                    .on_hover_text(sock.as_ref());
                });
            }
        }
    });

    ui.add_space(SPACE_LG);

    header_with_actions(
        ui,
        p,
        "Databases & Background Agents",
        Some("Homebrew services and macOS LaunchAgents (user domain, zero sudo)."),
        520.0,
        |ui| {
            if icon_button(ui, p, Icon::Refresh, "Refresh system services", None).clicked() {
                let _ = app.engine.send(EngineCommand::RefreshSystemServices);
            }
            if primary_button(ui, p, Some(Icon::Plus), "Add Service").clicked() {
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
        },
    );

    ui.add_space(SPACE_XS);
    for svc in &snap.system_services {
        let (icon, label, color) = sys_badge_info(&svc.state, p);
        let is_running = svc.state == devpanel_core::system::SystemServiceState::Running;
        card(p).show(ui, |ui| {
            let render_info = |ui: &mut Ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&svc.def.name).strong().size(TEXT_SECTION));
                    status_badge(ui, icon, label, color);
                    if let Some(port) = svc.def.port {
                        status_badge(ui, Icon::Ports, &format!(":{port}"), p.info);
                    }
                    if let Some(healthy) = svc.probe_healthy {
                        status_badge(
                            ui,
                            if healthy { Icon::Check } else { Icon::Alert },
                            if healthy { "Reachable" } else { "Unreachable" },
                            if healthy { p.ok } else { p.err },
                        );
                    }
                });
                ui.add(
                    egui::Label::new(
                        RichText::new(&svc.detail)
                            .size(TEXT_META)
                            .color(p.text_muted),
                    )
                    .truncate(),
                )
                .on_hover_text(&svc.detail);
            };
            let render_btns = |ui: &mut Ui, app: &mut DevPanelApp| {
                if svc.def.kind != SystemServiceKind::ExternalProbe {
                    if is_running {
                        if danger_button(ui, p, Some(Icon::Stop), "Stop").clicked() {
                            let _ = app.engine.send(EngineCommand::StopSystemService {
                                id: svc.def.id.clone(),
                            });
                        }
                        if icon_button(ui, p, Icon::Restart, "Restart service", None).clicked() {
                            let _ = app.engine.send(EngineCommand::RestartSystemService {
                                id: svc.def.id.clone(),
                            });
                        }
                    } else if primary_button(ui, p, Some(Icon::Play), "Start").clicked() {
                        let _ = app.engine.send(EngineCommand::StartSystemService {
                            id: svc.def.id.clone(),
                        });
                    }
                }
                if let Some(ref url) = svc.def.url
                    && icon_button(
                        ui,
                        p,
                        Icon::ExternalLink,
                        &format!("Open {url}"),
                        Some(p.info),
                    )
                    .clicked()
                    && let Err(e) = devpanel_core::macos_native::open_url(url)
                {
                    app.push_toast(e.to_string(), true);
                }
                if !svc.is_builtin
                    && icon_button(ui, p, Icon::Trash, "Remove user service", Some(p.err)).clicked()
                {
                    let _ = app.engine.send(EngineCommand::RemoveUserSystemService {
                        id: svc.def.id.clone(),
                    });
                }
            };
            if ui.available_width() >= 680.0 {
                ui.horizontal(|ui| {
                    let max_left = (ui.available_width() - 250.0).max(200.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(max_left, 0.0),
                        Layout::top_down(Align::Min),
                        render_info,
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.horizontal_wrapped(|ui| render_btns(ui, app));
                    });
                });
            } else {
                render_info(ui);
                ui.add_space(SPACE_XS);
                ui.horizontal_wrapped(|ui| render_btns(ui, app));
            }
        });
        ui.add_space(SPACE_SM);
    }
}

// =========================================================================
// D. LIVE LOGS (ANSI preserved, Pause/Resume scrolling, readable errors)
// =========================================================================

fn render_live_logs(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    card(p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            search_field(ui, p, &mut app.log_search, "Search logs…", 220.0);
            ui.checkbox(&mut app.log_regex, "Regex");
            for (lbl, val) in [
                ("All", None),
                ("Stdout", Some(LogStream::Stdout)),
                ("Stderr", Some(LogStream::Stderr)),
                ("System", Some(LogStream::System)),
            ] {
                if filter_chip(ui, p, app.log_stream_filter == val, lbl).clicked() {
                    app.log_stream_filter = val;
                    app.fetch_merged_logs_now();
                }
            }
        });
        ui.add_space(SPACE_XS);
        ui.horizontal_wrapped(|ui| {
            let pause_icon = if app.log_auto_scroll {
                Icon::Pause
            } else {
                Icon::Play
            };
            let pause_lbl = if app.log_auto_scroll {
                "Pause Scroll"
            } else {
                "Follow Logs"
            };
            if secondary_button(ui, p, Some(pause_icon), pause_lbl).clicked() {
                app.log_auto_scroll = !app.log_auto_scroll;
                if app.log_auto_scroll {
                    app.fetch_merged_logs_now();
                }
            }
            let copy_lbl = if app.is_recently_copied("merged_logs") {
                "Copied!"
            } else {
                "Copy"
            };
            if secondary_button(ui, p, Some(Icon::Copy), copy_lbl).clicked() {
                let txt: String = app
                    .merged_logs
                    .iter()
                    .map(|e| format!("[{}] {}", e.service_name, e.plain))
                    .collect::<Vec<_>>()
                    .join("\n");
                app.copy_with_feedback(ui.ctx(), "merged_logs", txt, "Copied logs to clipboard.");
            }
            if danger_button(ui, p, Some(Icon::Trash), "Clear").clicked() {
                if app.log_selected_services.is_empty() {
                    let _ = app
                        .engine
                        .send(EngineCommand::ClearLogs { service_id: None });
                } else {
                    for sid in app.log_selected_services.clone() {
                        let _ = app.engine.send(EngineCommand::ClearLogs {
                            service_id: Some(sid),
                        });
                    }
                }
                app.merged_logs.clear();
            }
        });

        let svc_chips: Vec<(String, String)> = app
            .snap
            .as_ref()
            .map(|snap| {
                snap.projects
                    .iter()
                    .flat_map(|pr| pr.services.iter())
                    .map(|s| (s.id.clone(), s.name.clone()))
                    .collect()
            })
            .unwrap_or_default();
        if !svc_chips.is_empty() {
            ui.add_space(SPACE_XS);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Service:")
                        .size(TEXT_CAPTION)
                        .color(p.text_muted),
                );
                for (sid, sname) in &svc_chips {
                    let sel = app.log_selected_services.contains(sid);
                    if filter_chip(ui, p, sel, sname).clicked() {
                        if sel {
                            app.log_selected_services.remove(sid);
                        } else {
                            app.log_selected_services.insert(sid.clone());
                        }
                        app.fetch_merged_logs_now();
                    }
                }
            });
        }
    });

    ui.add_space(SPACE_SM);

    let well_h = (ui.available_height() - 12.0).max(220.0);
    egui::Frame::new()
        .fill(p.bg_drawer)
        .stroke(egui::Stroke::new(1.0, p.drawer_border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            crate::design_system::dark_well_scope(ui, p, |ui| {
                ui.set_min_height(well_h);
                if app.merged_logs.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space((well_h * 0.25).max(32.0));
                        draw_icon(ui, Icon::Logs, 32.0, p.drawer_muted);
                        ui.add_space(SPACE_SM);
                        ui.label(
                            RichText::new("No logs yet")
                                .size(TEXT_SECTION)
                                .strong()
                                .color(p.drawer_fg),
                        );
                        ui.label(
                            RichText::new("Logs stream here in real time once you start a service. Secrets are redacted automatically.")
                                .size(TEXT_META)
                                .color(p.drawer_muted),
                        );
                    });
                } else {
                    egui::ScrollArea::both()
                        .id_salt("live_logs_scroll")
                        .max_height(well_h)
                        .stick_to_bottom(app.log_auto_scroll)
                        .show(ui, |ui| {
                            for entry in &app.merged_logs {
                                ui.horizontal(|ui| {
                                    // Always use light-on-dark tokens on permanently dark `bg_drawer` (fixes Light Mode WCAG AA).
                                    let stream_col = match entry.stream {
                                        LogStream::Stderr => p.drawer_err,
                                        LogStream::System => p.drawer_info,
                                        LogStream::Stdout => p.drawer_muted,
                                    };
                                    ui.label(
                                        RichText::new(format!(
                                            "{} [{:>12}]",
                                            entry.timestamp.format("%H:%M:%S"),
                                            truncate(&entry.service_name, 12)
                                        ))
                                        .monospace()
                                        .size(TEXT_CAPTION)
                                        .color(stream_col),
                                    )
                                    .on_hover_text(&entry.service_name);
                                    ui.label(spans_to_layout_job(
                                        &entry.spans,
                                        entry.stream,
                                        TEXT_MONO,
                                    ));
                                });
                            }
                        });
                }
            });
        });
}

// =========================================================================
// E. PORTS (Friendly explanations, conflict banner, clean table)
// =========================================================================

pub fn render_ports(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    let Some(snap) = app.snap.clone() else {
        return;
    };

    let conflicts_count = snap
        .ports
        .iter()
        .filter(|l| l.conflicts_with_service_id.is_some())
        .count();

    if conflicts_count == 0 {
        tinted_banner(p.ok).show(ui, |ui| {
            ui.horizontal(|ui| {
                draw_icon(ui, Icon::Check, 16.0, p.ok);
                ui.label(
                    RichText::new(
                        "No port conflicts detected — all configured services have clear ports.",
                    )
                    .size(TEXT_BODY)
                    .color(p.text_primary),
                );
            });
        });
    } else {
        tinted_banner(p.err).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                draw_icon(ui, Icon::Alert, 16.0, p.err);
                ui.label(
                    RichText::new(format!(
                        "{conflicts_count} port conflict(s) found. Click Resolve to switch to a free port or safely stop a process you own."
                    ))
                    .size(TEXT_BODY)
                    .color(p.err),
                );
            });
        });
    }

    ui.add_space(SPACE_MD);

    card(p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            search_field(
                ui,
                p,
                &mut app.port_search,
                "Search port, app, PID, or address…",
                240.0,
            );
            ui.checkbox(&mut app.port_only_conflicts, "Conflicts only");
            if icon_button(ui, p, Icon::Refresh, "Refresh listening ports", None).clicked() {
                app.set_busy("Scanning ports…");
                let _ = app.engine.send(EngineCommand::RefreshPorts);
            }
            ui.label(
                RichText::new("Check port:")
                    .size(TEXT_META)
                    .color(p.text_muted),
            );
            let te = ui.add(
                egui::TextEdit::singleline(&mut app.port_check_input)
                    .hint_text("3000")
                    .desired_width(68.0),
            );
            let enter = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (secondary_button(ui, p, Some(Icon::Search), "Check").clicked() || enter)
                && let Ok(port) = app.port_check_input.trim().parse::<u16>()
                && port > 0
            {
                let _ = app.engine.send(EngineCommand::CheckPort { port });
            }
            if let Some(ref res) = app.port_check_result {
                status_badge(
                    ui,
                    if res.available {
                        Icon::Check
                    } else {
                        Icon::Alert
                    },
                    if res.available { "Available" } else { "In Use" },
                    if res.available { p.ok } else { p.warn },
                );
                if let Some(sug) = res.suggested_free_port {
                    ui.label(
                        RichText::new(format!("Free: {sug}"))
                            .size(TEXT_META)
                            .color(p.text_secondary),
                    );
                }
            }
        });
        ui.add_space(SPACE_XS);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Quick ports:")
                    .size(TEXT_CAPTION)
                    .color(p.text_muted),
            );
            for qp in [
                3000u16, 3001, 4000, 4200, 5000, 5173, 5432, 6379, 8000, 8080, 8081, 9000,
            ] {
                let s = qp.to_string();
                let active = app.port_search == s;
                if filter_chip(ui, p, active, &s).clicked() {
                    if active {
                        app.port_search.clear();
                    } else {
                        app.port_search = s;
                    }
                }
            }
        });
    });

    ui.add_space(SPACE_MD);

    let needle = app.port_search.to_lowercase();
    let rows: Vec<_> = snap
        .ports
        .iter()
        .filter(|l| !app.port_only_conflicts || l.conflicts_with_service_id.is_some())
        .filter(|l| {
            needle.is_empty()
                || l.port.to_string().contains(&needle)
                || l.process_name.to_lowercase().contains(&needle)
                || l.bind_addr.to_lowercase().contains(&needle)
                || l.pid.to_string().contains(&needle)
        })
        .collect();

    if rows.is_empty() {
        empty_state(
            ui,
            p,
            Icon::Ports,
            "No matching listening ports",
            "Try clearing your search filter or clicking Refresh.",
            p.info,
            |ui| {
                if secondary_button(ui, p, None, "Clear Filter").clicked() {
                    app.port_search.clear();
                    app.port_only_conflicts = false;
                }
            },
        );
        return;
    }

    card(p).show(ui, |ui| {
        let compact_ports = ui.available_width() < 620.0;
        let num_cols = if compact_ports { 5 } else { 7 };
        egui::ScrollArea::horizontal()
            .id_salt("ports_table_scroll")
            .show(ui, |ui| {
                egui::Grid::new("ports_table_ds")
                    .striped(true)
                    .num_columns(num_cols)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        let headers: &[&str] = if compact_ports {
                            &["Port", "Address", "Application", "Status", "Action"]
                        } else {
                            &[
                                "Port",
                                "Protocol",
                                "Address",
                                "PID",
                                "Application",
                                "Status",
                                "Action",
                            ]
                        };
                        for hdr in headers {
                            ui.label(
                                RichText::new(*hdr)
                                    .strong()
                                    .size(TEXT_CAPTION)
                                    .color(p.text_muted),
                            );
                        }
                        ui.end_row();

                        for l in rows {
                            ui.label(
                                RichText::new(l.port.to_string())
                                    .monospace()
                                    .strong()
                                    .size(TEXT_MONO),
                            );
                            if !compact_ports {
                                status_badge(ui, Icon::Ports, l.ip_family.display_label(), p.info);
                            }
                            ui.label(
                                RichText::new(truncate(&l.bind_addr, 24))
                                    .monospace()
                                    .size(TEXT_META)
                                    .color(p.text_secondary),
                            )
                            .on_hover_text(&l.bind_addr);
                            if !compact_ports {
                                ui.label(
                                    RichText::new(l.pid.to_string()).monospace().size(TEXT_META),
                                );
                            }
                            let app_lbl =
                                l.managed_service_name.as_deref().unwrap_or(&l.process_name);
                            ui.label(RichText::new(truncate(app_lbl, 28)).size(TEXT_BODY))
                                .on_hover_text(app_lbl);
                            if l.is_managed {
                                status_badge(ui, Icon::Dot, "Managed", p.ok);
                            } else if l.conflicts_with_service_id.is_some() {
                                status_badge(ui, Icon::Alert, "Conflict", p.err);
                            } else {
                                status_badge(ui, Icon::ExternalLink, "External", p.text_muted);
                            }
                            if l.conflicts_with_service_id.is_some()
                                || (l.is_external && l.is_owned_by_current_user)
                            {
                                if secondary_button(ui, p, Some(Icon::Wrench), "Resolve").clicked()
                                {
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
                                ui.label(RichText::new("—").size(TEXT_META).color(p.text_muted));
                            }
                            ui.end_row();
                        }
                    });
            });
    });
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
