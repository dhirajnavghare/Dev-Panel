use crate::app::{ActivityTab, DevPanelApp, SettingsSection};
use crate::design_system::{
    Icon, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_META, TEXT_MONO,
    card, draw_icon, empty_state, form_row, nav_item, primary_button, secondary_button,
    section_header, segmented_tabs, status_badge, subtle_panel,
};
use crate::theme::Palette;
use devpanel_core::doctor::CheckSeverity;
use devpanel_core::models::{QuitAction, RestartPolicy, ThemeMode};
use devpanel_core::runtime::EngineCommand;
use egui::{Align, Layout, RichText, Ui};

// =========================================================================
// F. ACTIVITY (Events Timeline | Health Doctor)
// =========================================================================

pub fn render_activity(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    ui.horizontal(|ui| {
        segmented_tabs(
            ui,
            p,
            &mut app.activity_tab,
            &[
                (ActivityTab::Events, Icon::Activity, "Event History"),
                (ActivityTab::HealthDoctor, Icon::Heart, "Health Doctor"),
            ],
        );
    });
    ui.add_space(SPACE_LG);

    match app.activity_tab {
        ActivityTab::Events => render_events_timeline(app, ui, p),
        ActivityTab::HealthDoctor => render_health_doctor(app, ui, p),
    }
}

fn render_events_timeline(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    let Some(snap) = app.snap.clone() else {
        return;
    };

    if snap.audit_events.is_empty() {
        empty_state(
            ui,
            p,
            Icon::Activity,
            "No activity recorded yet",
            "Service starts, stops, approvals, config restores, and MCP calls appear here with secrets automatically redacted.",
            p.info,
            |_| {},
        );
        return;
    }

    card(p).show(ui, |ui| {
        section_header(
            ui,
            p,
            "Recent Activity",
            Some("Latest security-redacted events across DevPanel"),
        );
        ui.add_space(SPACE_SM);
        for ev in &snap.audit_events {
            ui.horizontal_wrapped(|ui| {
                draw_icon(
                    ui,
                    if ev.ok { Icon::Check } else { Icon::Alert },
                    14.0,
                    if ev.ok { p.ok } else { p.err },
                );
                ui.label(
                    RichText::new(ev.timestamp.format("%Y-%m-%d %H:%M:%S").to_string())
                        .monospace()
                        .size(TEXT_CAPTION)
                        .color(p.text_muted),
                );
                status_badge(ui, Icon::Info, &ev.category, p.info);
                ui.label(
                    RichText::new(&ev.action)
                        .strong()
                        .size(TEXT_BODY)
                        .color(p.text_primary),
                );
            });
            ui.horizontal(|ui| {
                ui.add_space(22.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(&ev.detail)
                            .size(TEXT_META)
                            .color(p.text_secondary),
                    )
                    .wrap(),
                );
            });
            ui.add_space(SPACE_XS);
        }
    });
}

fn render_health_doctor(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    let Some(snap) = app.snap.clone() else {
        return;
    };
    let doc = &snap.doctor;

    card(p).show(ui, |ui| {
        crate::design_system::header_with_actions(
            ui,
            p,
            "Environment Health Doctor",
            Some(&format!(
                "{} passed · {} warning(s) · {} issue(s)",
                doc.ok_count, doc.warning_count, doc.error_count
            )),
            560.0,
            |ui| {
                status_badge(
                    ui,
                    if doc.overall_ok {
                        Icon::Check
                    } else {
                        Icon::Alert
                    },
                    if doc.overall_ok {
                        "Healthy"
                    } else {
                        "Needs Attention"
                    },
                    if doc.overall_ok { p.ok } else { p.err },
                );
                let copy_lbl = if app.is_recently_copied("doctor_report") {
                    "Copied!"
                } else {
                    "Copy Report"
                };
                if secondary_button(ui, p, Some(Icon::Copy), copy_lbl).clicked() {
                    app.copy_with_feedback(
                        ui.ctx(),
                        "doctor_report",
                        snap.diagnostics_text.clone(),
                        "Copied secret-redacted diagnostics report.",
                    );
                }
                if primary_button(ui, p, Some(Icon::Refresh), "Run Check").clicked() {
                    app.set_busy("Running health checks…");
                    let _ = app.engine.send(EngineCommand::RunDoctor);
                }
            },
        );
    });

    ui.add_space(SPACE_MD);

    for check in &doc.checks {
        let (icon, color) = match check.severity {
            CheckSeverity::Ok => (Icon::Check, p.ok),
            CheckSeverity::Warning => (Icon::Alert, p.warn),
            CheckSeverity::Error => (Icon::Alert, p.err),
        };
        card(p).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                draw_icon(ui, icon, 15.0, color);
                ui.label(RichText::new(&check.title).strong().size(TEXT_BODY));
                status_badge(ui, Icon::Info, &check.category, p.info);
                status_badge(ui, icon, check.severity.display_label(), color);
            });
            ui.label(
                RichText::new(&check.detail)
                    .size(TEXT_META)
                    .color(p.text_secondary),
            );
            if let Some(ref rem) = check.remediation {
                ui.label(
                    RichText::new(format!("Next step: {rem}"))
                        .size(TEXT_META)
                        .color(p.ok),
                );
            }
        });
        ui.add_space(SPACE_SM);
    }
}

// =========================================================================
// G. SETTINGS (8 clean macOS-style sections)
// =========================================================================

pub fn render_settings(app: &mut DevPanelApp, ui: &mut Ui, p: &Palette) {
    let Some(snap) = app.snap.clone() else {
        return;
    };

    let sections = [
        (SettingsSection::General, Icon::Settings, "General"),
        (SettingsSection::Appearance, Icon::Sparkle, "Appearance"),
        (SettingsSection::Shortcuts, Icon::Command, "Shortcuts"),
        (SettingsSection::Permissions, Icon::Shield, "Permissions"),
        (SettingsSection::Environment, Icon::Folder, "Environment"),
        (SettingsSection::Runtimes, Icon::Cpu, "Runtime Versions"),
        (SettingsSection::Notifications, Icon::Info, "Notifications"),
        (
            SettingsSection::SecurityPrivacy,
            Icon::Shield,
            "Security & Privacy",
        ),
        (
            SettingsSection::McpIntegration,
            Icon::Command,
            "MCP Integration",
        ),
        (SettingsSection::Updates, Icon::Refresh, "Updates"),
        (SettingsSection::Advanced, Icon::Wrench, "Advanced"),
        (SettingsSection::About, Icon::Heart, "About"),
    ];

    let stacked = ui.available_width() < 700.0;
    let render_pane = |ui: &mut Ui, app: &mut DevPanelApp| {
        let mut cfg = snap.config.clone();
        let mut changed = false;

        match app.settings_section {
            SettingsSection::General => {
                card(p).show(ui, |ui| {
                        section_header(
                            ui,
                            p,
                            "General",
                            Some("Control window behavior and startup defaults."),
                        );
                        ui.add_space(SPACE_MD);
                        form_row(
                            ui,
                            p,
                            "Keep running in menu bar",
                            "Closing the window hides DevPanel without stopping your services.",
                            |ui| {
                                changed |= ui.checkbox(&mut cfg.general.close_to_tray, "").changed();
                            },
                        );
                        ui.separator();
                        form_row(
                            ui,
                            p,
                            "When quitting DevPanel",
                            "Choose whether to ask, stop all services, or leave them running.",
                            |ui| {
                                egui::ComboBox::from_id_salt("quit_pref")
                                    .selected_text(match cfg.general.default_quit_action {
                                        QuitAction::Ask => "Ask every time",
                                        QuitAction::StopAll => "Stop all services",
                                        QuitAction::Detach => "Detach & keep running",
                                    })
                                    .show_ui(ui, |ui| {
                                        changed |= ui
                                            .selectable_value(
                                                &mut cfg.general.default_quit_action,
                                                QuitAction::Ask,
                                                "Ask every time",
                                            )
                                            .changed();
                                        changed |= ui
                                            .selectable_value(
                                                &mut cfg.general.default_quit_action,
                                                QuitAction::StopAll,
                                                "Stop all services",
                                            )
                                            .changed();
                                        changed |= ui
                                            .selectable_value(
                                                &mut cfg.general.default_quit_action,
                                                QuitAction::Detach,
                                                "Detach & keep running",
                                            )
                                            .changed();
                                    });
                            },
                        );
                        ui.separator();
                        form_row(
                            ui,
                            p,
                            "Launch at login (SMAppService)",
                            "Uses Apple's native Ventura+ Login Item API. Requires packaged DevPanel.app.",
                            |ui| {
                                let state = *app.cached_login_item.get_or_insert_with(
                                    devpanel_core::macos_native::login_item_status,
                                );
                                let color = match state {
                                    devpanel_core::macos_native::LoginItemState::Enabled => p.ok,
                                    devpanel_core::macos_native::LoginItemState::RequiresApproval => p.warn,
                                    _ => p.text_muted,
                                };
                                ui.horizontal(|ui| {
                                    status_badge(ui, Icon::Clock, state.label(), color);
                                    let is_on = state
                                        == devpanel_core::macos_native::LoginItemState::Enabled;
                                    let btn_lbl = if is_on { "Disable" } else { "Enable" };
                                    if secondary_button(ui, p, None, btn_lbl).clicked() {
                                        match devpanel_core::macos_native::set_login_item_enabled(
                                            !is_on,
                                        ) {
                                            Ok(next) => {
                                                app.cached_login_item = Some(next);
                                                app.push_toast(
                                                    format!("Launch at login: {}", next.label()),
                                                    false,
                                                );
                                            }
                                            Err(e) => app.push_toast(e.to_string(), true),
                                        }
                                    }
                                });
                            },
                        );
                        ui.separator();
                        form_row(
                            ui,
                            p,
                            "First-run setup guide",
                            "Walk through onboarding again anytime.",
                            |ui| {
                                if secondary_button(ui, p, Some(Icon::Sparkle), "Open Wizard")
                                    .clicked()
                                {
                                    app.onboarding_step = 0;
                                    app.onboarding_force_open = true;
                                }
                            },
                        );
                    });
            }
            SettingsSection::Appearance => {
                card(p).show(ui, |ui| {
                    section_header(
                        ui,
                        p,
                        "Appearance",
                        Some("Match your macOS appearance or choose a fixed theme."),
                    );
                    ui.add_space(SPACE_MD);
                    form_row(
                        ui,
                        p,
                        "Theme",
                        "System follows macOS Light/Dark Mode automatically.",
                        |ui| {
                            let mut theme_val = cfg.general.theme;
                            if segmented_tabs(
                                ui,
                                p,
                                &mut theme_val,
                                &[
                                    (ThemeMode::System, Icon::Monitor, "System"),
                                    (ThemeMode::Light, Icon::Sun, "Light"),
                                    (ThemeMode::Dark, Icon::Moon, "Dark"),
                                ],
                            ) {
                                cfg.general.theme = theme_val;
                                changed = true;
                            }
                        },
                    );
                });
            }
            SettingsSection::Shortcuts => {
                card(p).show(ui, |ui| {
                        section_header(
                            ui,
                            p,
                            "Global & In-App Shortcuts",
                            Some("Global shortcuts use macOS Carbon hotkeys so they work without Accessibility permission. Restart DevPanel after changing global bindings."),
                        );
                        ui.add_space(SPACE_SM);
                        form_row(
                            ui,
                            p,
                            "Enable global hotkeys",
                            "Listens for Quick Launcher (Alt+Space) and Clipboard Manager (Alt+Shift+Space) in background.",
                            |ui| {
                                changed |= ui
                                    .checkbox(&mut cfg.shortcuts.global_hotkeys_enabled, "")
                                    .changed();
                            },
                        );
                        ui.separator();
                        for act in devpanel_core::shortcuts::ShortcutAction::ALL {
                            let val = cfg
                                .shortcuts
                                .bindings
                                .entry(act)
                                .or_insert_with(|| act.default_binding().to_string());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(act.display_name()).strong());
                                changed |= ui
                                    .add(egui::TextEdit::singleline(val).desired_width(170.0))
                                    .changed();
                            });
                        }
                        for w in cfg.shortcuts.detect_conflicts() {
                            ui.horizontal(|ui| {
                                draw_icon(ui, Icon::Alert, 13.0, p.warn);
                                ui.label(RichText::new(w).size(TEXT_META).color(p.warn));
                            });
                        }
                        ui.separator();
                        ui.label(RichText::new("Shortcut Reference").strong().size(TEXT_META));
                        for (cat, keys, desc) in devpanel_core::shortcuts::shortcut_reference() {
                            ui.horizontal(|ui| {
                                status_badge(ui, Icon::Command, keys, p.accent);
                                ui.label(RichText::new(format!("{cat}: {desc}")).size(TEXT_CAPTION).color(p.text_secondary));
                            });
                        }
                    });
            }
            SettingsSection::Permissions => {
                card(p).show(ui, |ui| {
                        section_header(
                            ui,
                            p,
                            "macOS Permissions & Privacy",
                            Some("DevPanel never bypasses TCC. Optional permissions can be opened directly in System Settings."),
                        );
                        let refresh_perms = secondary_button(ui, p, Some(Icon::Refresh), "Re-check Permissions").clicked();
                        let should_refresh = refresh_perms
                            || app
                                .cached_permissions
                                .as_ref()
                                .is_none_or(|(at, _)| at.elapsed() > std::time::Duration::from_secs(5));
                        if should_refresh {
                            app.cached_permissions = Some((
                                std::time::Instant::now(),
                                devpanel_core::permissions::inspect_macos_permissions(),
                            ));
                        }
                        let perms = app
                            .cached_permissions
                            .as_ref()
                            .map(|(_, v)| v.clone())
                            .unwrap_or_default();
                        ui.add_space(SPACE_SM);
                        for perm in perms {
                            subtle_panel(p).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(&perm.name).strong());
                                            let col = match perm.state {
                                                devpanel_core::permissions::PermissionState::Granted => p.ok,
                                                devpanel_core::permissions::PermissionState::NotGranted => p.warn,
                                                _ => p.info,
                                            };
                                            status_badge(ui, Icon::Shield, perm.state.label(), col);
                                        });
                                        ui.label(RichText::new(&perm.required_for).size(TEXT_META).color(p.text_secondary));
                                        ui.label(RichText::new(&perm.notes).size(TEXT_CAPTION).color(p.text_muted));
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if secondary_button(ui, p, Some(Icon::ExternalLink), "Open Settings").clicked() {
                                            let _ = devpanel_core::macos_native::open_url(&perm.settings_url);
                                        }
                                    });
                                });
                            });
                            ui.add_space(SPACE_XS);
                        }
                    });
            }
            SettingsSection::Environment => {
                card(p).show(ui, |ui| {
                        section_header(
                            ui,
                            p,
                            "Environment",
                            Some("Ensures Homebrew, nvm, SDKMAN, Cargo, and PHP are visible when launched from Finder."),
                        );
                        ui.add_space(SPACE_MD);
                        form_row(
                            ui,
                            p,
                            "Capture login-shell PATH",
                            &format!("Shell: {}", snap.shell_name),
                            |ui| {
                                changed |= ui
                                    .checkbox(&mut cfg.general.capture_login_shell_env, "")
                                    .changed();
                            },
                        );
                        ui.separator();
                        form_row(
                            ui,
                            p,
                            "Auto-switch port when busy",
                            "Automatically launch services on the next free local port without modifying project files or saved approvals.",
                            |ui| {
                                changed |= ui
                                    .checkbox(&mut cfg.general.auto_reassign_port, "")
                                    .changed();
                            },
                        );
                        ui.separator();
                        form_row(
                            ui,
                            p,
                            "Refresh environment now",
                            "Re-reads your login shell and rescans Node.js & Java managers.",
                            |ui| {
                                if secondary_button(ui, p, Some(Icon::Refresh), "Refresh Env")
                                    .clicked()
                                {
                                    app.set_busy("Refreshing environment…");
                                    let _ = app.engine.send(EngineCommand::RefreshRuntimesAndEnv);
                                }
                            },
                        );
                    });
            }
            SettingsSection::Runtimes => {
                card(p).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        section_header(
                            ui,
                            p,
                            &format!("Node.js Versions ({})", snap.runtimes.node.len()),
                            Some("Discovered via nvm, fnm, Volta, mise, asdf, and Homebrew."),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if secondary_button(ui, p, Some(Icon::Refresh), "Rescan").clicked() {
                                app.set_busy("Scanning runtimes…");
                                let _ = app.engine.send(EngineCommand::RefreshRuntimesAndEnv);
                            }
                        });
                    });
                    ui.add_space(SPACE_SM);
                    if snap.runtimes.node.is_empty() {
                        ui.label(
                            RichText::new("No Node.js installations found.")
                                .size(TEXT_META)
                                .color(p.text_muted),
                        );
                    } else {
                        for inst in &snap.runtimes.node {
                            ui.horizontal(|ui| {
                                status_badge(ui, Icon::Check, inst.manager.display_name(), p.ok);
                                ui.label(RichText::new(&inst.version).strong());
                                ui.label(
                                    RichText::new(inst.executable.display().to_string())
                                        .monospace()
                                        .size(TEXT_CAPTION)
                                        .color(p.text_muted),
                                );
                            });
                        }
                    }
                });
                ui.add_space(SPACE_MD);
                card(p).show(ui, |ui| {
                    section_header(
                        ui,
                        p,
                        &format!("Java / JDK Versions ({})", snap.runtimes.java.len()),
                        Some("Discovered via macOS JVMs, Homebrew, SDKMAN, mise, and asdf."),
                    );
                    ui.add_space(SPACE_SM);
                    if snap.runtimes.java.is_empty() {
                        ui.label(
                            RichText::new("No JDK installations found.")
                                .size(TEXT_META)
                                .color(p.text_muted),
                        );
                    } else {
                        for inst in &snap.runtimes.java {
                            ui.horizontal(|ui| {
                                status_badge(ui, Icon::Info, inst.manager.display_name(), p.info);
                                ui.label(RichText::new(&inst.version).strong());
                                ui.label(
                                    RichText::new(inst.home_dir.display().to_string())
                                        .monospace()
                                        .size(TEXT_CAPTION)
                                        .color(p.text_muted),
                                );
                            });
                        }
                    }
                });
            }
            SettingsSection::Notifications => {
                card(p).show(ui, |ui| {
                    section_header(
                        ui,
                        p,
                        "Notifications",
                        Some("Choose which in-app alerts DevPanel surfaces."),
                    );
                    ui.add_space(SPACE_MD);
                    form_row(
                        ui,
                        p,
                        "Error & crash alerts",
                        "Show a toast banner when a service crashes or fails to launch.",
                        |ui| {
                            ui.checkbox(&mut app.notify_on_crash, "");
                        },
                    );
                    ui.separator();
                    form_row(
                        ui,
                        p,
                        "Command approval reminders",
                        "Highlight unapproved repository commands in Overview and Services.",
                        |ui| {
                            ui.checkbox(&mut app.notify_on_approval, "");
                        },
                    );
                    ui.separator();
                    form_row(
                        ui,
                        p,
                        "Port conflict warnings",
                        "Flag occupied ports before launching services.",
                        |ui| {
                            ui.checkbox(&mut app.notify_on_port_conflict, "");
                        },
                    );
                });
            }
            SettingsSection::SecurityPrivacy => {
                card(p).show(ui, |ui| {
                    section_header(
                        ui,
                        p,
                        "Security & Privacy",
                        Some("DevPanel is local-first with zero telemetry and safe defaults."),
                    );
                    ui.add_space(SPACE_MD);
                    form_row(
                        ui,
                        p,
                        "Allow LAN QR exposure",
                        "Still requires explicit confirmation each time you expose a service.",
                        |ui| {
                            changed |= ui.checkbox(&mut cfg.lan.enabled, "").changed();
                        },
                    );
                    ui.separator();
                    form_row(
                        ui,
                        p,
                        "Shell history discovery consent",
                        "Opt-in only. Processed strictly in memory and never saved to disk.",
                        |ui| {
                            changed |= ui.checkbox(&mut cfg.history.opted_in, "").changed();
                        },
                    );
                });
                ui.add_space(SPACE_MD);
                card(p).show(ui, |ui| {
                        section_header(
                            ui,
                            p,
                            "macOS Keychain (com.devpanel.app)",
                            Some("Store a backup copy of your MCP bearer token directly in your encrypted login Keychain via Security.framework."),
                        );
                        ui.add_space(SPACE_SM);
                        ui.horizontal_wrapped(|ui| {
                            match app.cached_keychain_mcp {
                                Some(true) => {
                                    status_badge(ui, Icon::Check, "Stored in Keychain", p.ok);
                                }
                                Some(false) => {
                                    status_badge(ui, Icon::Ring, "Not Stored", p.text_muted);
                                }
                                None => {
                                    status_badge(ui, Icon::Shield, "Not Checked", p.info);
                                }
                            }
                            if secondary_button(ui, p, Some(Icon::Refresh), "Check Status")
                                .clicked()
                            {
                                app.cached_keychain_mcp = Some(
                                    devpanel_core::keychain::has_secret("mcp_bearer_token"),
                                );
                            }
                            if primary_button(
                                ui,
                                p,
                                Some(Icon::Shield),
                                "Save MCP Token to Keychain",
                            )
                            .clicked()
                            {
                                match devpanel_core::keychain::store_secret(
                                    "mcp_bearer_token",
                                    &snap.mcp_token,
                                ) {
                                    Ok(()) => {
                                        app.cached_keychain_mcp = Some(true);
                                        app.push_toast(
                                            "Saved MCP token to macOS Keychain (com.devpanel.app).",
                                            false,
                                        );
                                    }
                                    Err(e) => app.push_toast(e.to_string(), true),
                                }
                            }
                            if app.cached_keychain_mcp == Some(true)
                                && secondary_button(ui, p, Some(Icon::Trash), "Remove").clicked()
                            {
                                match devpanel_core::keychain::delete_secret("mcp_bearer_token") {
                                    Ok(()) => {
                                        app.cached_keychain_mcp = Some(false);
                                        app.push_toast(
                                            "Removed MCP token from macOS Keychain.",
                                            false,
                                        );
                                    }
                                    Err(e) => app.push_toast(e.to_string(), true),
                                }
                            }
                        });
                    });
                ui.add_space(SPACE_MD);
                card(p).show(ui, |ui| {
                    section_header(ui, p, "Active Protection Modules", None);
                    ui.add_space(SPACE_SM);
                    for m in &snap.modules {
                        ui.horizontal_wrapped(|ui| {
                            status_badge(ui, Icon::Shield, &format!("Phase {}", m.phase), p.accent);
                            ui.label(RichText::new(&m.name).strong().size(TEXT_BODY));
                            ui.label(
                                RichText::new(&m.description)
                                    .size(TEXT_META)
                                    .color(p.text_muted),
                            );
                        });
                    }
                });
            }
            SettingsSection::McpIntegration => {
                card(p).show(ui, |ui| {
                        crate::design_system::header_with_actions(
                            ui,
                            p,
                            "MCP Integration (AI Coding Agents)",
                            Some("Strictly 7 scoped tools over a 0600 local socket — zero arbitrary shell access."),
                            520.0,
                            |ui| {
                                status_badge(
                                    ui,
                                    if snap.uds_listening {
                                        Icon::Dot
                                    } else {
                                        Icon::Alert
                                    },
                                    if snap.uds_listening {
                                        "Connected (UDS 0600)"
                                    } else {
                                        "Offline"
                                    },
                                    if snap.uds_listening { p.ok } else { p.err },
                                );
                            },
                        );
                        ui.add_space(SPACE_SM);
                        crate::design_system::inset_panel(p).show(ui, |ui| {
                            ui.label(
                                RichText::new("1. Copy this snippet into your MCP client (e.g. Claude Desktop or Cursor):\n2. Restart your client to discover DevPanel's 7 tools.")
                                    .size(TEXT_META)
                                    .color(p.text_secondary),
                            );
                            ui.add_space(SPACE_XS);
                            let snippet = r#"{
  "mcpServers": {
    "devpanel": {
      "command": "/Applications/DevPanel.app/Contents/MacOS/devpanel-mcp"
    }
  }
}"#;
                            egui::ScrollArea::horizontal()
                                .id_salt("mcp_json_scroll")
                                .show(ui, |ui| {
                                    ui.label(RichText::new(snippet).monospace().size(TEXT_MONO));
                                });
                            ui.add_space(SPACE_XS);
                            let c_lbl = if app.is_recently_copied("mcp_json") {
                                "Copied!"
                            } else {
                                "Copy Client JSON"
                            };
                            if primary_button(ui, p, Some(Icon::Copy), c_lbl).clicked() {
                                app.copy_with_feedback(
                                    ui.ctx(),
                                    "mcp_json",
                                    snippet.to_string(),
                                    "Copied MCP configuration snippet.",
                                );
                            }
                        });
                        ui.add_space(SPACE_SM);
                        let sock = format!("Socket path: {}", snap.paths.socket_path.display());
                        ui.add(
                            egui::Label::new(
                                RichText::new(&sock)
                                    .monospace()
                                    .size(TEXT_CAPTION)
                                    .color(p.text_muted),
                            )
                            .truncate(),
                        )
                        .on_hover_text(sock);
                    });

                ui.add_space(SPACE_MD);
                card(p).show(ui, |ui| {
                        section_header(
                            ui,
                            p,
                            "Localhost Streamable HTTP (Optional)",
                            Some("Disabled by default. Strictly bound to 127.0.0.1 with a 256-bit Bearer token and Host/Origin checks."),
                        );
                        ui.add_space(SPACE_SM);
                        form_row(
                            ui,
                            p,
                            "Enable localhost HTTP endpoint",
                            "Use only if your MCP client requires HTTP instead of stdio UDS. Restart devpanel-mcp --http after changing.",
                            |ui| {
                                changed |= ui.checkbox(&mut cfg.mcp.http_enabled, "").changed();
                            },
                        );
                        ui.separator();
                        ui.add_space(SPACE_XS);
                        let shown = if app.reveal_mcp_token {
                            snap.mcp_token.clone()
                        } else {
                            "•".repeat(24)
                        };
                        egui::ScrollArea::horizontal()
                            .id_salt("mcp_tok_scroll")
                            .show(ui, |ui| {
                                ui.label(RichText::new(shown).monospace().size(TEXT_MONO));
                            });
                        ui.horizontal_wrapped(|ui| {
                            if secondary_button(
                                ui,
                                p,
                                None,
                                if app.reveal_mcp_token { "Hide" } else { "Reveal" },
                            )
                            .clicked()
                            {
                                app.reveal_mcp_token = !app.reveal_mcp_token;
                            }
                            let tok_lbl = if app.is_recently_copied("mcp_tok") {
                                "Copied!"
                            } else {
                                "Copy"
                            };
                            if secondary_button(ui, p, Some(Icon::Copy), tok_lbl).clicked() {
                                app.copy_with_feedback(
                                    ui.ctx(),
                                    "mcp_tok",
                                    snap.mcp_token.clone(),
                                    "Copied MCP bearer token.",
                                );
                            }
                            if secondary_button(ui, p, Some(Icon::Refresh), "Rotate").clicked() {
                                app.cached_keychain_mcp = None;
                                let _ = app.engine.send(EngineCommand::RotateMcpToken);
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("HTTP Port:").size(TEXT_META));
                            ui.add(
                                egui::TextEdit::singleline(&mut app.http_port_draft)
                                    .desired_width(80.0),
                            );
                            if secondary_button(ui, p, Some(Icon::Check), "Save Port").clicked() {
                                match app.http_port_draft.trim().parse::<u16>() {
                                    Ok(port) if port > 0 => {
                                        cfg.mcp.http_port = port;
                                        changed = true;
                                        app.push_toast(format!("Saved HTTP port {port}."), false);
                                    }
                                    _ => {
                                        app.push_toast(
                                            "Enter a valid TCP port (1–65535).",
                                            true,
                                        );
                                    }
                                }
                            }
                        });
                    });
            }
            SettingsSection::Updates => {
                card(p).show(ui, |ui| {
                        crate::design_system::header_with_actions(
                            ui,
                            p,
                            "Software Updates (GitHub Releases)",
                            Some("Verified over HTTPS + strict Ed25519 signature + SHA-256 checksum. User data stays intact across upgrades."),
                            520.0,
                            |ui| {
                                status_badge(ui, Icon::Shield, &cfg.general.update_channel, p.info);
                            },
                        );
                        ui.add_space(SPACE_SM);
                        form_row(
                            ui,
                            p,
                            "Current version",
                            &format!(
                                "v{} ({})",
                                env!("CARGO_PKG_VERSION"),
                                devpanel_core::updater::current_arch_key()
                            ),
                            |ui| {
                                if app.update_state.checking || app.update_state.downloading {
                                    ui.spinner();
                                } else if primary_button(
                                    ui,
                                    p,
                                    Some(Icon::Refresh),
                                    "Check for Updates",
                                )
                                .clicked()
                                {
                                    app.start_update_check(false);
                                }
                            },
                        );
                        ui.separator();
                        form_row(
                            ui,
                            p,
                            "Automatically check on startup",
                            "Read-only check against GitHub Releases when signing key is pinned (zero telemetry).",
                            |ui| {
                                changed |= ui
                                    .checkbox(&mut cfg.general.auto_check_updates, "")
                                    .changed();
                            },
                        );
                        if !app.update_state.latest_status.is_empty() {
                            ui.add_space(SPACE_SM);
                            subtle_panel(p).show(ui, |ui| {
                                ui.label(
                                    RichText::new(&app.update_state.latest_status)
                                        .size(TEXT_BODY)
                                        .color(if app.update_state.last_error.is_some() {
                                            p.err
                                        } else {
                                            p.text_primary
                                        }),
                                );
                                if let Some(ref err) = app.update_state.last_error {
                                    ui.label(
                                        RichText::new(err)
                                            .size(TEXT_CAPTION)
                                            .color(p.text_muted),
                                    );
                                }
                            });
                        }
                        if app.update_state.downloading {
                            ui.add_space(SPACE_SM);
                            ui.add(
                                egui::ProgressBar::new(app.update_state.progress)
                                    .text(&app.update_state.progress_label)
                                    .animate(true),
                            );
                        }
                        if let Some(upd) = app.update_state.available.clone() {
                            ui.add_space(SPACE_SM);
                            subtle_panel(p).show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!("Release Notes — v{}", upd.manifest.version))
                                        .strong()
                                        .size(TEXT_META),
                                );
                                egui::ScrollArea::vertical()
                                    .max_height(130.0)
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(&upd.manifest.release_notes)
                                                .size(TEXT_META)
                                                .color(p.text_secondary),
                                        );
                                    });
                                ui.add_space(SPACE_XS);
                                ui.horizontal_wrapped(|ui| {
                                    if let Some(staged) = app.update_state.staged.clone() {
                                        if primary_button(
                                            ui,
                                            p,
                                            Some(Icon::Restart),
                                            "Install & Restart",
                                        )
                                        .clicked()
                                        {
                                            if let Some(target) =
                                                devpanel_core::updater::current_app_bundle_path()
                                            {
                                                match devpanel_core::updater::spawn_bundle_swap_and_relaunch(
                                                    &staged,
                                                    &target,
                                                    std::process::id(),
                                                    true,
                                                ) {
                                                    Ok(()) => {
                                                        let _ = app
                                                            .engine
                                                            .send(EngineCommand::QuitDetach);
                                                    }
                                                    Err(e) => app.push_toast(e.to_string(), true),
                                                }
                                            } else {
                                                app.push_toast(
                                                    "In-place install requires running from a packaged DevPanel.app bundle.",
                                                    true,
                                                );
                                            }
                                        }
                                    } else if !app.update_state.downloading
                                        && primary_button(
                                            ui,
                                            p,
                                            Some(Icon::ArrowRight),
                                            "Download & Verify",
                                        )
                                        .clicked()
                                    {
                                        app.start_update_download();
                                    }
                                    if secondary_button(
                                        ui,
                                        p,
                                        Some(Icon::ExternalLink),
                                        "View Release",
                                    )
                                    .clicked()
                                        && let Err(e) = devpanel_core::macos_native::open_url(
                                            &upd.manifest.release_url,
                                        )
                                    {
                                        app.push_toast(e.to_string(), true);
                                    }
                                });
                            });
                        }
                        ui.add_space(SPACE_SM);
                        ui.horizontal_wrapped(|ui| {
                            if secondary_button(
                                ui,
                                p,
                                Some(Icon::ExternalLink),
                                "Open GitHub Releases",
                            )
                            .clicked()
                                && let Err(e) = devpanel_core::macos_native::open_url(
                                    devpanel_core::updater::DEFAULT_RELEASES_PAGE,
                                )
                            {
                                app.push_toast(e.to_string(), true);
                            }
                            if app.update_state.last_error.is_some()
                                && !app.update_state.checking
                                && secondary_button(ui, p, Some(Icon::Refresh), "Retry Check")
                                    .clicked()
                            {
                                app.start_update_check(false);
                            }
                        });
                    });
            }
            SettingsSection::Advanced => {
                card(p).show(ui, |ui| {
                    section_header(
                        ui,
                        p,
                        "Crash Recovery Defaults",
                        Some(
                            "Automatic restart behavior when managed processes exit unexpectedly.",
                        ),
                    );
                    ui.add_space(SPACE_SM);
                    let mut pol = cfg.crash_recovery.policy;
                    if segmented_tabs(
                        ui,
                        p,
                        &mut pol,
                        &[
                            (RestartPolicy::Disabled, Icon::Stop, "Off"),
                            (RestartPolicy::OnFailure, Icon::Alert, "On Failure"),
                            (RestartPolicy::Always, Icon::Restart, "Always"),
                        ],
                    ) {
                        cfg.crash_recovery.policy = pol;
                        changed = true;
                    }
                    ui.add_space(SPACE_SM);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Max retries:");
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut cfg.crash_recovery.max_retries)
                                    .range(1..=20),
                            )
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

                ui.add_space(SPACE_MD);
                card(p).show(ui, |ui| {
                    section_header(
                        ui,
                        p,
                        "Configuration Files & Backups (schema_version = 1)",
                        Some("Atomic writes with automatic timestamped backups."),
                    );
                    ui.add_space(SPACE_SM);
                    let cfg_path = format!("Config: {}", snap.paths.config_dir.display());
                    ui.add(
                        egui::Label::new(RichText::new(&cfg_path).monospace().size(TEXT_CAPTION))
                            .truncate(),
                    )
                    .on_hover_text(cfg_path);
                    let data_path = format!("Data:   {}", snap.paths.data_dir.display());
                    ui.add(
                        egui::Label::new(RichText::new(&data_path).monospace().size(TEXT_CAPTION))
                            .truncate(),
                    )
                    .on_hover_text(data_path);
                    ui.add_space(SPACE_SM);
                    ui.horizontal_wrapped(|ui| {
                        if secondary_button(ui, p, Some(Icon::Folder), "Open Config Folder")
                            .clicked()
                            && let Err(e) = devpanel_core::macos_native::open_with_default(
                                &snap.paths.config_dir,
                            )
                        {
                            app.push_toast(e.to_string(), true);
                        }
                        if secondary_button(ui, p, Some(Icon::Refresh), "Reload TOML").clicked() {
                            let _ = app.engine.send(EngineCommand::ReloadConfig);
                        }
                    });
                    if !snap.backups.is_empty() {
                        ui.add_space(SPACE_SM);
                        ui.label(
                            RichText::new("Recent Backups")
                                .size(TEXT_META)
                                .strong()
                                .color(p.text_secondary),
                        );
                        for bak in snap.backups.iter().take(6) {
                            let label = bak
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("backup.toml");
                            ui.horizontal_wrapped(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(label)
                                            .monospace()
                                            .size(TEXT_CAPTION)
                                            .color(p.text_muted),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(bak.to_string_lossy().as_ref());
                                if secondary_button(ui, p, Some(Icon::Restart), "Restore").clicked()
                                {
                                    let _ = app.engine.send(EngineCommand::RestoreBackup {
                                        backup_path: bak.clone(),
                                    });
                                }
                            });
                        }
                    }
                });
            }
            SettingsSection::About => {
                card(p).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (ir, _) =
                                ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
                            ui.painter()
                                .rect_filled(ir, egui::CornerRadius::same(11), p.accent_fill);
                            crate::design_system::paint_icon(
                                ui.painter(),
                                egui::Rect::from_center_size(ir.center(), egui::vec2(24.0, 24.0)),
                                Icon::Layers,
                                egui::Color32::WHITE,
                            );
                            ui.add_space(SPACE_XS);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("DevPanel")
                                            .size(20.0)
                                            .strong()
                                            .color(p.text_primary),
                                    );
                                    status_badge(
                                        ui,
                                        Icon::Sparkle,
                                        &format!("v{}", env!("CARGO_PKG_VERSION")),
                                        p.accent,
                                    );
                                });
                                ui.label(
                                    RichText::new(
                                        "Native macOS Productivity & Developer Control Center",
                                    )
                                    .size(TEXT_META)
                                    .color(p.text_secondary),
                                );
                            });
                        });
                        ui.add_space(SPACE_MD);
                        ui.separator();
                        ui.add_space(SPACE_SM);

                        form_row(
                            ui,
                            p,
                            "Developer",
                            "Creator & maintainer of DevPanel",
                            |ui| {
                                ui.label(
                                    RichText::new("Dhiraj Navghare")
                                        .size(TEXT_BODY)
                                        .strong()
                                        .color(p.text_primary),
                                );
                            },
                        );
                        ui.separator();
                        form_row(
                            ui,
                            p,
                            "Website",
                            "https://dhirajnavghare.com",
                            |ui| {
                                ui.horizontal(|ui| {
                                    if secondary_button(
                                        ui,
                                        p,
                                        Some(Icon::ExternalLink),
                                        "Open",
                                    )
                                    .clicked()
                                        && let Err(e) = devpanel_core::macos_native::open_url(
                                            "https://dhirajnavghare.com",
                                        )
                                    {
                                        app.push_toast(e.to_string(), true);
                                    }
                                    let lbl = if app.is_recently_copied("about_web") {
                                        "Copied!"
                                    } else {
                                        "Copy"
                                    };
                                    if secondary_button(ui, p, Some(Icon::Copy), lbl).clicked() {
                                        app.copy_with_feedback(
                                            ui.ctx(),
                                            "about_web",
                                            "https://dhirajnavghare.com".into(),
                                            "Copied website URL.",
                                        );
                                    }
                                });
                            },
                        );
                        ui.separator();
                        form_row(
                            ui,
                            p,
                            "Contact",
                            "https://dhirajnavghare.com/contact",
                            |ui| {
                                ui.horizontal(|ui| {
                                    if secondary_button(
                                        ui,
                                        p,
                                        Some(Icon::ExternalLink),
                                        "Open",
                                    )
                                    .clicked()
                                        && let Err(e) = devpanel_core::macos_native::open_url(
                                            "https://dhirajnavghare.com/contact",
                                        )
                                    {
                                        app.push_toast(e.to_string(), true);
                                    }
                                    let lbl = if app.is_recently_copied("about_contact") {
                                        "Copied!"
                                    } else {
                                        "Copy"
                                    };
                                    if secondary_button(ui, p, Some(Icon::Copy), lbl).clicked() {
                                        app.copy_with_feedback(
                                            ui.ctx(),
                                            "about_contact",
                                            "https://dhirajnavghare.com/contact".into(),
                                            "Copied contact URL.",
                                        );
                                    }
                                });
                            },
                        );
                        ui.separator();
                        form_row(
                            ui,
                            p,
                            "Email",
                            "mail@dhirajnavghare.com",
                            |ui| {
                                ui.horizontal(|ui| {
                                    if secondary_button(
                                        ui,
                                        p,
                                        Some(Icon::ExternalLink),
                                        "Send Email",
                                    )
                                    .clicked()
                                        && let Err(e) = devpanel_core::macos_native::open_url(
                                            "mailto:mail@dhirajnavghare.com",
                                        )
                                    {
                                        app.push_toast(e.to_string(), true);
                                    }
                                    let lbl = if app.is_recently_copied("about_email") {
                                        "Copied!"
                                    } else {
                                        "Copy"
                                    };
                                    if secondary_button(ui, p, Some(Icon::Copy), lbl).clicked() {
                                        app.copy_with_feedback(
                                            ui.ctx(),
                                            "about_email",
                                            "mail@dhirajnavghare.com".into(),
                                            "Copied email address.",
                                        );
                                    }
                                });
                            },
                        );
                        ui.add_space(SPACE_MD);
                        subtle_panel(p).show(ui, |ui| {
                            ui.label(
                                RichText::new("Copyright © 2026 Dhiraj Navghare · MIT License · Local-first, zero telemetry.")
                                    .size(TEXT_CAPTION)
                                    .color(p.text_muted),
                            );
                        });
                    });
            }
        }

        if changed {
            let _ = app
                .engine
                .send(EngineCommand::UpdateAppConfig { config: cfg });
        }
    };

    if stacked {
        egui::ScrollArea::horizontal()
            .id_salt("settings_sec_hscroll")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (sec, _icon, label) in sections {
                        if crate::design_system::filter_chip(
                            ui,
                            p,
                            app.settings_section == sec,
                            label,
                        )
                        .clicked()
                        {
                            app.settings_section = sec;
                        }
                    }
                });
            });
        ui.add_space(SPACE_SM);
        render_pane(ui, app);
    } else {
        ui.horizontal_top(|ui| {
            // Left sub-navigation pane (scrollable so all 12 sections fit on compact heights)
            ui.allocate_ui_with_layout(
                egui::vec2(204.0, ui.available_height().max(240.0)),
                Layout::top_down(Align::LEFT),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("settings_nav_scroll")
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (sec, icon, label) in sections {
                                if nav_item(
                                    ui,
                                    p,
                                    icon,
                                    label,
                                    app.settings_section == sec,
                                    None,
                                    None,
                                )
                                .clicked()
                                {
                                    app.settings_section = sec;
                                }
                            }
                        });
                },
            );

            ui.add_space(SPACE_MD);

            let right_w = ui.available_width().min(960.0);
            ui.allocate_ui_with_layout(
                egui::vec2(right_w, 0.0),
                Layout::top_down(Align::Min),
                |ui| render_pane(ui, app),
            );
        });
    }
}
