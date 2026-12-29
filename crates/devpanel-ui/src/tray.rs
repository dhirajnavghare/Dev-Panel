use devpanel_core::models::{Project, ServiceLifecycle, ServiceRuntimeStatus};
use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use std::collections::BTreeMap;
use std::sync::Arc;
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
    action_rx: Receiver<TrayAction>,
    item_actions: BTreeMap<String, TrayAction>,
    last_signature: String,
    menu_rx: Receiver<muda::MenuEvent>,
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

        let (menu_tx, menu_rx) = mpsc::channel();
        let ctx_menu = egui_ctx.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |ev: MenuEvent| {
            let _ = menu_tx.send(ev);
            ctx_menu.request_repaint();
        })));

        let (click_tx, click_rx) = mpsc::channel();
        let ctx_click = egui_ctx;
        TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
            let _ = click_tx.send(ev);
            ctx_click.request_repaint();
        }));

        let (_unused_tx, action_rx) = mpsc::channel();
        let mut item_actions = BTreeMap::new();
        item_actions.insert("show".to_string(), TrayAction::ShowWindow);
        item_actions.insert("quit".to_string(), TrayAction::QuitPrompt);

        Some(Self {
            tray,
            action_rx,
            item_actions,
            last_signature: String::new(),
            menu_rx,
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
            let start_all =
                MenuItem::with_id("start_all", "Start All Approved Services", true, None);
            let stop_all = MenuItem::with_id("stop_all", "Stop All Running Services", true, None);
            actions.insert("start_all".into(), TrayAction::StartAll);
            actions.insert("stop_all".into(), TrayAction::StopAll);
            let _ = menu.append_items(&[&start_all, &stop_all]);
            let _ = menu.append(&PredefinedMenuItem::separator());

            for p in projects.iter().take(8) {
                let sub = Submenu::new(&p.name, true);
                for s in &p.services {
                    let st = statuses
                        .get(&s.id)
                        .map(|r| &r.lifecycle)
                        .unwrap_or(&ServiceLifecycle::Stopped);
                    let verb = if st.is_active() { "Stop" } else { "Start" };
                    let dot = if *st == ServiceLifecycle::Running {
                        "●"
                    } else if st.is_active() {
                        "◐"
                    } else {
                        "○"
                    };
                    let item_id = format!("svc:{}", s.id);
                    let item =
                        MenuItem::with_id(&item_id, format!("{dot} {verb} {}", s.name), true, None);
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
        let _ = self
            .tray
            .set_tooltip(Some(format!("DevPanel ({running_count} running)")));
    }

    pub fn poll_actions(&self) -> Vec<TrayAction> {
        let mut out = Vec::new();
        while let Ok(a) = self.action_rx.try_recv() {
            out.push(a);
        }
        while let Ok(ev) = self.menu_rx.try_recv() {
            if let Some(action) = self.item_actions.get(ev.id.as_ref()) {
                out.push(action.clone());
            }
        }
        while let Ok(ev) = self.click_rx.try_recv() {
            if let TrayIconEvent::DoubleClick { .. } = ev {
                out.push(TrayAction::ShowWindow);
            }
        }
        out
    }
}

/// Generates a crisp 32x32 monochrome template glyph (rounded dashboard panel icon)
/// suitable for macOS light/dark menu bars.
fn build_tray_icon() -> Option<Icon> {
    let size = 32u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let border = ((4..=27).contains(&x) && (5..=26).contains(&y))
                && (x <= 6 || x >= 25 || y <= 7 || y >= 24);
            // Inner split bar + dot simulating a DevPanel control window.
            let divider = (11..=13).contains(&y) && (6..=25).contains(&x);
            let bar1 = (16..=18).contains(&y) && (10..=21).contains(&x);
            let bar2 = (20..=22).contains(&y) && (10..=17).contains(&x);
            if border || divider || bar1 || bar2 {
                let idx = ((y * size + x) * 4) as usize;
                rgba[idx] = 255;
                rgba[idx + 1] = 255;
                rgba[idx + 2] = 255;
                rgba[idx + 3] = 255;
            }
        }
    }
    Icon::from_rgba(rgba, size, size).ok()
}
