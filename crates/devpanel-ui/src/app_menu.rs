//! Native macOS application menu bar (`NSMenu`) built with `muda`.
//!
//! Provides standard Apple Human Interface Guidelines menus (`DevPanel`, `File`, `Edit`,
//! `View`, `Services`, `Window`, `Help`) with native `PredefinedMenuItem` actions for text
//! editing and window management, while routing custom actions through a single shared
//! `MenuEvent` channel shared with `tray.rs`.

use muda::accelerator::{Accelerator, Code, Modifiers};
use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMenuAction {
    About,
    CheckForUpdates,
    Settings,
    QuitPrompt,
    AddProject,
    QuickLauncher,
    CommandPalette,
    NewFileTab,
    ViewOverview,
    ViewProjects,
    ViewServices,
    ViewPorts,
    ViewActivity,
    ViewFiles,
    ViewProcesses,
    ViewLiveLogs,
    ViewHealthDoctor,
    ToggleDrawer,
    ToggleSidebar,
    ShowWindow,
    CloseWindow,
    StartAll,
    StopAll,
    RefreshAll,
    OpenWebsite,
    OpenContact,
    OpenWizard,
}

/// Initializes the single global `muda::MenuEvent` handler for both the native `NSMenu` bar
/// and the `NSStatusItem` tray dropdown so neither overwrites the other.
pub fn init_menu_event_channel(egui_ctx: egui::Context) -> Receiver<MenuEvent> {
    let (tx, rx) = mpsc::channel();
    MenuEvent::set_event_handler(Some(Arc::new(move |ev: MenuEvent| {
        let _ = tx.send(ev);
        egui_ctx.request_repaint();
    })));
    rx
}

/// Holds the live native macOS `NSMenu` bar so AppKit retains it for the app lifetime.
pub struct AppMenuBar {
    _menu: Menu,
}

impl AppMenuBar {
    #[cfg(target_os = "macos")]
    pub fn init() -> Option<Self> {
        let menu = Menu::new();

        // --- DevPanel ---
        let app_sub = Submenu::new("DevPanel", true);
        let _ = app_sub.append_items(&[
            &MenuItem::with_id("app:about", "About DevPanel", true, None),
            &MenuItem::with_id("app:check_updates", "Check for Updates…", true, None),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id(
                "app:settings",
                "Settings…",
                true,
                Some(Accelerator::new(Modifiers::META, Code::Comma)),
            ),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::services(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(None),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id(
                "app:quit",
                "Quit DevPanel…",
                true,
                Some(Accelerator::new(Modifiers::META, Code::KeyQ)),
            ),
        ]);

        // --- File ---
        let file_sub = Submenu::new("File", true);
        let _ = file_sub.append_items(&[
            &MenuItem::with_id(
                "app:add_project",
                "Add Project Folder…",
                true,
                Some(Accelerator::new(Modifiers::META, Code::KeyO)),
            ),
            &MenuItem::with_id(
                "app:palette",
                "Command Palette…",
                true,
                Some(Accelerator::new(Modifiers::META, Code::KeyK)),
            ),
            // No accelerator here so Carbon global Option+Space never double-triggers.
            &MenuItem::with_id("app:launcher", "Quick Launcher…", true, None),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id("app:new_file_tab", "New File Explorer Tab", true, None),
            &MenuItem::with_id(
                "app:close_window",
                "Close Window",
                true,
                Some(Accelerator::new(Modifiers::META, Code::KeyW)),
            ),
        ]);

        // --- Edit (native responder chain for Cut/Copy/Paste/Select All/Undo/Redo) ---
        let edit_sub = Submenu::new("Edit", true);
        let _ = edit_sub.append_items(&[
            &PredefinedMenuItem::undo(None),
            &PredefinedMenuItem::redo(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::cut(None),
            &PredefinedMenuItem::copy(None),
            &PredefinedMenuItem::paste(None),
            &PredefinedMenuItem::select_all(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::emoji_and_symbols(None),
        ]);

        // --- View ---
        let view_sub = Submenu::new("View", true);
        let _ = view_sub.append_items(&[
            &MenuItem::with_id(
                "app:view_overview",
                "Overview",
                true,
                Some(Accelerator::new(Modifiers::META, Code::Digit1)),
            ),
            &MenuItem::with_id(
                "app:view_projects",
                "Projects",
                true,
                Some(Accelerator::new(Modifiers::META, Code::Digit2)),
            ),
            &MenuItem::with_id(
                "app:view_services",
                "Services",
                true,
                Some(Accelerator::new(Modifiers::META, Code::Digit3)),
            ),
            &MenuItem::with_id(
                "app:view_ports",
                "Ports",
                true,
                Some(Accelerator::new(Modifiers::META, Code::Digit4)),
            ),
            &MenuItem::with_id(
                "app:view_activity",
                "Activity",
                true,
                Some(Accelerator::new(Modifiers::META, Code::Digit5)),
            ),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id(
                "app:view_files",
                "File Explorer",
                true,
                Some(Accelerator::new(
                    Modifiers::META | Modifiers::SHIFT,
                    Code::KeyE,
                )),
            ),
            &MenuItem::with_id(
                "app:view_processes",
                "Processes",
                true,
                Some(Accelerator::new(
                    Modifiers::META | Modifiers::SHIFT,
                    Code::KeyP,
                )),
            ),
            &MenuItem::with_id(
                "app:view_logs",
                "Live Logs",
                true,
                Some(Accelerator::new(Modifiers::META, Code::KeyL)),
            ),
            &MenuItem::with_id(
                "app:view_doctor",
                "Health Doctor",
                true,
                Some(Accelerator::new(
                    Modifiers::META | Modifiers::SHIFT,
                    Code::KeyH,
                )),
            ),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id(
                "app:toggle_drawer",
                "Toggle Output Drawer",
                true,
                Some(Accelerator::new(Modifiers::META, Code::KeyD)),
            ),
            &MenuItem::with_id(
                "app:toggle_sidebar",
                "Toggle Sidebar",
                true,
                Some(Accelerator::new(Modifiers::META, Code::Backslash)),
            ),
            &PredefinedMenuItem::fullscreen(None),
        ]);

        // --- Services ---
        let svc_sub = Submenu::new("Services", true);
        let _ = svc_sub.append_items(&[
            &MenuItem::with_id("app:start_all", "Start All Approved Services", true, None),
            &MenuItem::with_id("app:stop_all", "Stop All Running Services", true, None),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id(
                "app:refresh",
                "Refresh All Statuses",
                true,
                Some(Accelerator::new(Modifiers::META, Code::KeyR)),
            ),
        ]);

        // --- Window ---
        let win_sub = Submenu::new("Window", true);
        let _ = win_sub.append_items(&[
            &MenuItem::with_id("app:show_window", "Show DevPanel", true, None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::minimize(None),
            &PredefinedMenuItem::zoom(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::bring_all_to_front(None),
        ]);

        // --- Help ---
        let help_sub = Submenu::new("Help", true);
        let _ = help_sub.append_items(&[
            &MenuItem::with_id("app:wizard", "Open Setup Wizard…", true, None),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id("app:website", "Developer Website", true, None),
            &MenuItem::with_id("app:contact", "Contact Developer", true, None),
        ]);

        let _ = menu.append_items(&[
            &app_sub, &file_sub, &edit_sub, &view_sub, &svc_sub, &win_sub, &help_sub,
        ]);

        menu.init_for_nsapp();
        Some(Self { _menu: menu })
    }

    #[cfg(not(target_os = "macos"))]
    pub fn init() -> Option<Self> {
        None
    }

    /// Maps an `NSMenu` event identifier (`"app:*"`) to a typed action.
    pub fn action_for_id(id: &str) -> Option<AppMenuAction> {
        Some(match id {
            "app:about" => AppMenuAction::About,
            "app:check_updates" => AppMenuAction::CheckForUpdates,
            "app:settings" => AppMenuAction::Settings,
            "app:quit" => AppMenuAction::QuitPrompt,
            "app:add_project" => AppMenuAction::AddProject,
            "app:palette" => AppMenuAction::CommandPalette,
            "app:launcher" => AppMenuAction::QuickLauncher,
            "app:new_file_tab" => AppMenuAction::NewFileTab,
            "app:view_overview" => AppMenuAction::ViewOverview,
            "app:view_projects" => AppMenuAction::ViewProjects,
            "app:view_services" => AppMenuAction::ViewServices,
            "app:view_ports" => AppMenuAction::ViewPorts,
            "app:view_activity" => AppMenuAction::ViewActivity,
            "app:view_files" => AppMenuAction::ViewFiles,
            "app:view_processes" => AppMenuAction::ViewProcesses,
            "app:view_logs" => AppMenuAction::ViewLiveLogs,
            "app:view_doctor" => AppMenuAction::ViewHealthDoctor,
            "app:toggle_drawer" => AppMenuAction::ToggleDrawer,
            "app:toggle_sidebar" => AppMenuAction::ToggleSidebar,
            "app:show_window" => AppMenuAction::ShowWindow,
            "app:close_window" => AppMenuAction::CloseWindow,
            "app:start_all" => AppMenuAction::StartAll,
            "app:stop_all" => AppMenuAction::StopAll,
            "app:refresh" => AppMenuAction::RefreshAll,
            "app:website" => AppMenuAction::OpenWebsite,
            "app:contact" => AppMenuAction::OpenContact,
            "app:wizard" => AppMenuAction::OpenWizard,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_app_menu_ids_and_ignores_tray_ids() {
        assert_eq!(
            AppMenuBar::action_for_id("app:about"),
            Some(AppMenuAction::About)
        );
        assert_eq!(
            AppMenuBar::action_for_id("app:quit"),
            Some(AppMenuAction::QuitPrompt)
        );
        assert_eq!(
            AppMenuBar::action_for_id("app:view_files"),
            Some(AppMenuAction::ViewFiles)
        );
        assert_eq!(AppMenuBar::action_for_id("svc:backend"), None);
        assert_eq!(AppMenuBar::action_for_id("show"), None);
    }
}
