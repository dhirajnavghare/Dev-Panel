use devpanel_core::models::{Project, ServiceLifecycle, ServiceRuntimeStatus};
use muda::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use std::collections::BTreeMap;
use std::sync::mpsc::{self, Receiver};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone)]
pub enum TrayAction {
    ShowWindow,
    ToggleService(String),
    StartAll,
    StopAll,
    QuitPrompt,
}

/// Manages the native macOS menu bar status item (`NSStatusItem`).
///
/// SAFETY: Must be created and updated on the main UI thread (AppKit requirement).
pub struct TrayController {
    tray: TrayIcon,
    item_actions: BTreeMap<String, TrayAction>,
    last_signature: String,
    click_rx: Receiver<TrayIconEvent>,
}

impl TrayController {
    pub fn init(egui_ctx: egui::Context) -> Option<Self> {
        let icon = build_tray_icon()?;
        let menu = Menu::new();
        let show_item = MenuItem::with_id("show", "Show DevPanel", true, None);
        let sep = PredefinedMenuItem::separator();
        let quit_item = MenuItem::with_id("quit", "Quit DevPanel…", true, None);
        let _ = menu.append_items(&[&show_item, &sep, &quit_item]);

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("DevPanel — Local Dev Environment")
            .with_icon_templated(icon)
            .build()
            .ok()?;

        let (click_tx, click_rx) = mpsc::channel();
        let ctx_click = egui_ctx;
        TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
            let _ = click_tx.send(ev);
            ctx_click.request_repaint();
        }));

        let mut item_actions = BTreeMap::new();
        item_actions.insert("show".to_string(), TrayAction::ShowWindow);
        item_actions.insert("quit".to_string(), TrayAction::QuitPrompt);

        Some(Self {
            tray,
            item_actions,
            last_signature: String::new(),
            click_rx,
        })
    }

    /// Rebuilds the macOS menu bar dropdown whenever project services or running states change.
    pub fn sync_menu(
        &mut self,
        projects: &[Project],
        statuses: &BTreeMap<String, ServiceRuntimeStatus>,
    ) {
        let mut sig_parts = Vec::new();
        let mut running_count = 0usize;
        let mut total_count = 0usize;
        for p in projects {
            sig_parts.push(format!("P:{}:{}", p.id, p.name));
            for s in &p.services {
                total_count += 1;
                let st = statuses
                    .get(&s.id)
                    .map(|r| &r.lifecycle)
                    .unwrap_or(&ServiceLifecycle::Stopped);
                if st.is_active() {
                    running_count += 1;
                }
                sig_parts.push(format!("{}:{}:{:?}", s.id, s.name, st));
            }
        }
        let sig = sig_parts.join("|");
        if sig == self.last_signature {
            return;
        }
        self.last_signature = sig;

        let menu = Menu::new();
        let mut actions = BTreeMap::new();

        let status_header = MenuItem::new(
            format!("DevPanel — {running_count}/{total_count} running"),
            false,
            None,
        );
        let _ = menu.append(&status_header);

        let show_item = MenuItem::with_id("show", "Show DevPanel", true, None);
        actions.insert("show".into(), TrayAction::ShowWindow);
        let _ = menu.append(&show_item);
        let _ = menu.append(&PredefinedMenuItem::separator());

        if !projects.is_empty() {
            let start_all = MenuItem::with_id(
                "start_all",
                "Start All Approved Services",
                running_count < total_count,
                None,
            );
            let stop_all = MenuItem::with_id(
                "stop_all",
                "Stop All Running Services",
                running_count > 0,
                None,
            );
            actions.insert("start_all".into(), TrayAction::StartAll);
            actions.insert("stop_all".into(), TrayAction::StopAll);
            let _ = menu.append_items(&[&start_all, &stop_all]);
            let _ = menu.append(&PredefinedMenuItem::separator());

            for p in projects {
                let pname: String = if p.name.chars().count() > 30 {
                    format!("{}…", p.name.chars().take(29).collect::<String>())
                } else {
                    p.name.clone()
                };
                let sub = Submenu::new(&pname, true);
                for s in &p.services {
                    let st = statuses
                        .get(&s.id)
                        .map(|r| &r.lifecycle)
                        .unwrap_or(&ServiceLifecycle::Stopped);
                    let verb = if st.is_active() { "Stop" } else { "Start" };
                    let dot = match st {
                        ServiceLifecycle::Running => "●",
                        ServiceLifecycle::Crashed
                        | ServiceLifecycle::Failed
                        | ServiceLifecycle::PortConflict
                        | ServiceLifecycle::BlockedByDependency => "▲",
                        _ if st.is_active() => "◐",
                        _ => "○",
                    };
                    let sname: String = if s.name.chars().count() > 28 {
                        format!("{}…", s.name.chars().take(27).collect::<String>())
                    } else {
                        s.name.clone()
                    };
                    let item_id = format!("svc:{}", s.id);
                    let item =
                        MenuItem::with_id(&item_id, format!("{dot} {verb} {sname}"), true, None);
                    actions.insert(item_id, TrayAction::ToggleService(s.id.clone()));
                    let _ = sub.append(&item);
                }
                let _ = menu.append(&sub);
            }
            let _ = menu.append(&PredefinedMenuItem::separator());
        }

        let quit_item = MenuItem::with_id("quit", "Quit DevPanel…", true, None);
        actions.insert("quit".into(), TrayAction::QuitPrompt);
        let _ = menu.append(&quit_item);

        self.item_actions = actions;
        self.tray.set_menu(Some(Box::new(menu)));
        let _ = self.tray.set_tooltip(Some(format!(
            "DevPanel — {running_count}/{total_count} running"
        )));
    }

    pub fn action_for_menu_id(&self, id: &str) -> Option<TrayAction> {
        self.item_actions.get(id).cloned()
    }

    pub fn poll_clicks(&self) -> Vec<TrayAction> {
        let mut out = Vec::new();
        while let Ok(ev) = self.click_rx.try_recv() {
            if let TrayIconEvent::DoubleClick { .. } = ev {
                out.push(TrayAction::ShowWindow);
            }
        }
        out
    }
}

/// Generates a crisp 36x36 anti-aliased monochrome template glyph (rounded dashboard panel icon)
/// suitable for macOS light/dark Retina menu bars.
fn build_tray_icon() -> Option<Icon> {
    let size = 36u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let sdf_rrect = |px: f32, py: f32, l: f32, t: f32, w: f32, h: f32, r: f32| -> f32 {
        let qx = (px - (l + w * 0.5)).abs() - (w * 0.5 - r);
        let qy = (py - (t + h * 0.5)).abs() - (h * 0.5 - r);
        (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
    };
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let outer = sdf_rrect(fx, fy, 4.0, 5.0, 28.0, 26.0, 5.5);
            let inner = sdf_rrect(fx, fy, 6.8, 7.8, 22.4, 20.4, 3.2);
            let ring_d = outer.max(-inner);
            let divider_d = sdf_rrect(fx, fy, 6.8, 12.6, 22.4, 2.4, 0.5);
            let bar1_d = sdf_rrect(fx, fy, 11.0, 18.0, 13.5, 2.6, 1.2);
            let bar2_d = sdf_rrect(fx, fy, 11.0, 22.6, 9.5, 2.6, 1.2);
            let d = ring_d.min(divider_d).min(bar1_d).min(bar2_d);
            let a = (0.5 - d).clamp(0.0, 1.0);
            if a > 0.0 {
                let idx = ((y * size + x) * 4) as usize;
                rgba[idx] = 255;
                rgba[idx + 1] = 255;
                rgba[idx + 2] = 255;
                rgba[idx + 3] = (a * 255.0).round() as u8;
            }
        }
    }
    Icon::from_rgba(rgba, size, size).ok()
}
