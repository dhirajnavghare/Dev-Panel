use crate::app::{DevPanelApp, NavView, ProjectsTab, ServicesTab};
use crate::design_system::{
    Icon, RADIUS_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_META, TEXT_MONO, TEXT_TITLE,
    clamped_modal_size, draw_icon, inset_panel, kbd_chip, modal_backdrop, primary_button,
    secondary_button, status_badge,
};
use crate::theme::Palette;
use devpanel_core::runtime::EngineCommand;
use egui::{Align, Align2, CornerRadius, Layout, Margin, RichText, Stroke};

/// Interactive 7-step First-Run Setup Wizard helping newcomers onboard safely without a terminal.
pub fn render_onboarding_wizard(app: &mut DevPanelApp, ctx: &egui::Context, p: &Palette) {
    let should_show = app.onboarding_force_open
        || app
            .snap
            .as_ref()
            .is_some_and(|s| !s.config.general.onboarding_completed && s.projects.is_empty());

    if !should_show {
        return;
    }

    let step = app.onboarding_step.min(6);
    let step_titles = [
        "Welcome to DevPanel",
        "Add Your First Project",
        "Discovered Services",
        "Security Review",
        "Start Your Environment",
        "Logs & Health Doctor",
        "Shortcuts & AI Agents",
    ];

    if modal_backdrop(ctx, p, "onboarding_scrim", false) {
        return;
    }
    let size = clamped_modal_size(ctx, egui::vec2(640.0, 460.0), 340.0, 320.0);
    let body_max_h = (size.y - 165.0).max(120.0);

    egui::Window::new("DevPanel Setup Wizard")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .fixed_size(size)
        .frame(
            egui::Frame::new()
                .fill(p.bg_card)
                .stroke(Stroke::new(1.0, p.border_strong))
                .corner_radius(CornerRadius::same(RADIUS_LG))
                .inner_margin(Margin::same(20))
                .shadow(ctx.global_style().visuals.window_shadow),
        )
        .show(ctx, |ui| {
            // Step indicator + Skip
            ui.horizontal(|ui| {
                for idx in 0..7 {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(26.0, 5.0), egui::Sense::hover());
                    let col = if idx == step {
                        p.accent
                    } else if idx < step {
                        p.ok
                    } else {
                        p.border_strong
                    };
                    ui.painter().rect_filled(rect, 3.0, col);
                }
                ui.label(
                    RichText::new(format!("Step {} of 7", step + 1))
                        .size(TEXT_META)
                        .color(p.text_muted),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if secondary_button(ui, p, None, "Skip Setup").clicked() {
                        app.onboarding_force_open = false;
                        app.onboarding_step = 0;
                        let _ = app.engine.send(EngineCommand::CompleteOnboarding);
                    }
                });
            });

            ui.add_space(SPACE_MD);
            ui.label(
                RichText::new(step_titles[step])
                    .size(TEXT_TITLE)
                    .strong()
                    .color(p.text_primary),
            );
            ui.add_space(SPACE_XS);
            ui.separator();
            ui.add_space(SPACE_MD);

            egui::ScrollArea::vertical()
                .id_salt(("onboarding_body", step))
                .max_height(body_max_h)
                .auto_shrink([false, false])
                .show(ui, |ui| match step {
                0 => {
                    ui.label(
                        RichText::new(
                            "DevPanel is a native, open-source macOS control center for your local development environments — no terminal memorization required.",
                        )
                        .size(TEXT_BODY)
                        .color(p.text_secondary),
                    );
                    ui.add_space(SPACE_MD);
                    inset_panel(p).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 8.0;
                        for (icon, badge, text) in [
                            (
                                Icon::Shield,
                                "Local-First",
                                "Zero cloud accounts, zero telemetry, zero external syncing.",
                            ),
                            (
                                Icon::Check,
                                "Safe by Default",
                                "Repository commands never run until you review and approve them.",
                            ),
                            (
                                Icon::Heart,
                                "No sudo",
                                "User-scoped LaunchAgents and PID + start-time ownership guards.",
                            ),
                            (
                                Icon::Sparkle,
                                "MIT Open Source",
                                "Transparent Rust core with scoped 7-tool MCP integration.",
                            ),
                        ] {
                            ui.horizontal(|ui| {
                                status_badge(ui, icon, badge, p.ok);
                                ui.label(
                                    RichText::new(text)
                                        .color(p.text_secondary)
                                        .size(TEXT_META),
                                );
                            });
                        }
                    });
                }
                1 => {
                    ui.label(
                        RichText::new(
                            "Choose a local project folder (Java, Node.js, PHP/Laravel, Rust, or Docker Compose) or scan a workspace folder.",
                        )
                        .size(TEXT_BODY)
                        .color(p.text_secondary),
                    );
                    ui.add_space(SPACE_MD);
                    ui.horizontal(|ui| {
                        if primary_button(ui, p, Some(Icon::Plus), "Choose Project Folder…")
                            .clicked()
                        {
                            app.open_folder_picker_add_project();
                        }
                        if secondary_button(ui, p, Some(Icon::Folder), "Scan Workspace Folder…")
                            .clicked()
                            && app.open_folder_picker_scan()
                        {
                            app.active_view = NavView::Projects;
                            app.projects_tab = ProjectsTab::Discover;
                            app.onboarding_force_open = false;
                            let _ = app.engine.send(EngineCommand::CompleteOnboarding);
                        }
                    });
                    ui.add_space(SPACE_MD);
                    if let Some(ref snap) = app.snap {
                        inset_panel(p).show(ui, |ui| {
                            if snap.projects.is_empty() {
                                ui.label(
                                    RichText::new(
                                        "No project added yet — you can also click Next to explore DevPanel first.",
                                    )
                                    .size(TEXT_META)
                                    .color(p.text_muted),
                                );
                            } else {
                                for pr in &snap.projects {
                                    ui.horizontal(|ui| {
                                        draw_icon(ui, Icon::Check, 14.0, p.ok);
                                        ui.label(RichText::new(&pr.name).strong());
                                        ui.label(
                                            RichText::new(format!(
                                                "({} service(s))",
                                                pr.services.len()
                                            ))
                                            .size(TEXT_META)
                                            .color(p.text_muted),
                                        );
                                    });
                                }
                            }
                        });
                    }
                }
                2 => {
                    ui.label(
                        RichText::new(
                            "DevPanel inspects marker files (pom.xml, build.gradle, package.json, artisan, Cargo.toml, compose.yml) to propose runnable services.",
                        )
                        .size(TEXT_BODY)
                        .color(p.text_secondary),
                    );
                    ui.add_space(SPACE_SM);
                    if let Some(ref snap) = app.snap {
                        let svcs: Vec<_> = snap
                            .projects
                            .iter()
                            .flat_map(|pr| pr.services.iter())
                            .collect();
                        if svcs.is_empty() {
                            inset_panel(p).show(ui, |ui| {
                                ui.label(
                                    RichText::new(
                                        "Add a project in Step 2 to preview discovered services here.",
                                    )
                                    .size(TEXT_META)
                                    .color(p.text_muted),
                                );
                            });
                        } else {
                            for s in svcs {
                                inset_panel(p).show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        if let Some(ref st) = s.stack {
                                            status_badge(
                                                ui,
                                                Icon::Layers,
                                                st.display_name(),
                                                p.accent,
                                            );
                                        }
                                        ui.label(RichText::new(&s.name).strong());
                                    });
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(s.display_command())
                                                .monospace()
                                                .size(TEXT_MONO)
                                                .color(p.text_muted),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(s.display_command());
                                });
                                ui.add_space(4.0);
                            }
                        }
                    }
                }
                3 => {
                    ui.label(
                        RichText::new(
                            "Security Review: DevPanel hashes each repository-derived command with SHA-256 and refuses to execute it until you explicitly approve it.",
                        )
                        .size(TEXT_BODY)
                        .color(p.text_secondary),
                    );
                    ui.add_space(SPACE_SM);
                    if let Some(snap) = app.snap.clone() {
                        let pending: Vec<_> = snap
                            .projects
                            .iter()
                            .flat_map(|pr| pr.services.iter())
                            .filter(|s| !s.approval.approved)
                            .collect();
                        if pending.is_empty() {
                            inset_panel(p).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    draw_icon(ui, Icon::Check, 15.0, p.ok);
                                    ui.label(
                                        RichText::new(
                                            "All configured services are approved (or none added yet).",
                                        )
                                        .size(TEXT_META)
                                        .color(p.ok),
                                    );
                                });
                            });
                        } else {
                            if pending.len() > 1
                                && secondary_button(ui, p, Some(Icon::Check), "Approve All Pending")
                                    .clicked()
                            {
                                for s in &pending {
                                    let _ = app.engine.send(EngineCommand::ApproveService {
                                        service_id: s.id.clone(),
                                    });
                                }
                            }
                            ui.add_space(SPACE_XS);
                            for s in pending {
                                inset_panel(p).show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        status_badge(
                                            ui,
                                            Icon::Shield,
                                            "Review Required",
                                            p.warn,
                                        );
                                        ui.add(
                                            egui::Label::new(RichText::new(&s.name).strong())
                                                .truncate(),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if primary_button(
                                                    ui,
                                                    p,
                                                    Some(Icon::Check),
                                                    "Approve",
                                                )
                                                .clicked()
                                                {
                                                    let _ = app.engine.send(
                                                        EngineCommand::ApproveService {
                                                            service_id: s.id.clone(),
                                                        },
                                                    );
                                                }
                                            },
                                        );
                                    });
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(s.display_command())
                                                .monospace()
                                                .size(TEXT_MONO)
                                                .color(p.text_muted),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(s.display_command());
                                });
                                ui.add_space(4.0);
                            }
                        }
                    }
                }
                4 => {
                    ui.label(
                        RichText::new(
                            "Ready to launch! DevPanel orders dependencies automatically, probes readiness, and detects port conflicts non-destructively before starting services.",
                        )
                        .size(TEXT_BODY)
                        .color(p.text_secondary),
                    );
                    ui.add_space(SPACE_MD);
                    ui.horizontal_wrapped(|ui| {
                        if primary_button(ui, p, Some(Icon::Play), "Start All Approved Services")
                            .clicked()
                        {
                            app.set_busy("Starting approved services…");
                            let _ = app.engine.send(EngineCommand::StartAll);
                        }
                        if secondary_button(ui, p, Some(Icon::Layers), "Open System & Docker")
                            .clicked()
                        {
                            app.active_view = NavView::Services;
                            app.services_tab = ServicesTab::SystemAndDocker;
                            app.onboarding_force_open = false;
                        }
                    });
                }
                5 => {
                    ui.label(
                        RichText::new(
                            "Everything you need to monitor services and diagnose problems without digging through terminals:",
                        )
                        .size(TEXT_BODY)
                        .color(p.text_secondary),
                    );
                    ui.add_space(SPACE_SM);
                    inset_panel(p).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 8.0;
                        for (icon, label, desc) in [
                            (
                                Icon::Logs,
                                "Live Logs (⌘L)",
                                "Chronological ANSI-colored stream with search, pause scrolling, and secret redaction.",
                            ),
                            (
                                Icon::Heart,
                                "Health Doctor (⌘⇧H)",
                                "One-click checks for PATH, Docker, permissions, ports, and crashed services.",
                            ),
                            (
                                Icon::Ports,
                                "Ports & Conflicts (⌘4)",
                                "Native macOS IPv4/IPv6/dual-stack listener view with safe resolution.",
                            ),
                        ] {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                status_badge(ui, icon, label, p.info);
                                ui.label(
                                    RichText::new(desc)
                                        .color(p.text_secondary)
                                        .size(TEXT_META),
                                );
                            });
                        }
                    });
                }
                _ => {
                    ui.label(
                        RichText::new("You're all set! Here are your daily keyboard shortcuts:")
                            .size(TEXT_BODY)
                            .color(p.text_secondary),
                    );
                    ui.add_space(SPACE_SM);
                    inset_panel(p).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        for (shortcut, action) in [
                            ("⌘K", "Open Command Palette (↑/↓ and Enter)"),
                            ("⌥Space", "Open Global Quick Launcher anywhere on macOS"),
                            ("⌘1–5 / ⌘,", "Overview, Projects, Services, Ports, Activity, Settings"),
                            ("⌘O", "Add a project folder via native macOS picker"),
                            ("⌘D / ⌘\\", "Toggle bottom Output Drawer / collapse Sidebar"),
                            ("⌘L / ⌘⇧H", "Jump to Live Logs or Health Doctor"),
                        ] {
                            ui.horizontal(|ui| {
                                kbd_chip(ui, p, shortcut);
                                ui.label(
                                    RichText::new(action)
                                        .color(p.text_secondary)
                                        .size(TEXT_META),
                                );
                            });
                        }
                    });
                    ui.add_space(SPACE_SM);
                    ui.label(
                        RichText::new(
                            "Tip: Open Settings → MCP Integration anytime to connect AI coding agents safely using DevPanel's 7 scoped tools.",
                        )
                        .size(TEXT_META)
                        .color(p.text_muted),
                    );
                }
            });

            ui.add_space(SPACE_XS);
            ui.separator();
            ui.horizontal(|ui| {
                if step > 0 && secondary_button(ui, p, Some(Icon::ArrowLeft), "Back").clicked() {
                    app.onboarding_step = step - 1;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if step < 6 {
                        if primary_button(ui, p, Some(Icon::ArrowRight), "Next").clicked() {
                            app.onboarding_step = step + 1;
                        }
                    } else if primary_button(ui, p, Some(Icon::Check), "Finish Setup").clicked() {
                        app.onboarding_force_open = false;
                        app.onboarding_step = 0;
                        let _ = app.engine.send(EngineCommand::CompleteOnboarding);
                    }
                });
            });
        });
}
