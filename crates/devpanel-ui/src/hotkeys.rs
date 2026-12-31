//! Background global hotkeys (`global-hotkey`) and opt-in-safe clipboard watcher (`arboard`).
//!
//! Global shortcuts use Carbon `RegisterEventHotKey` on macOS, so they work in the
//! background without requiring Accessibility permission.

use devpanel_core::clipboard::{ClipboardItemKind, ClipboardStore};
use devpanel_core::macos_native::frontmost_app_bundle_id;
use devpanel_core::shortcuts::{ShortcutAction, ShortcutsConfig, normalize_binding};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::collections::BTreeMap;
use std::str::FromStr;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

pub struct GlobalHotkeyBridge {
    _manager: GlobalHotKeyManager,
    id_to_action: BTreeMap<u32, ShortcutAction>,
    rx: Receiver<GlobalHotKeyEvent>,
    pub registered_warnings: Vec<String>,
}

impl GlobalHotkeyBridge {
    pub fn init(cfg: &ShortcutsConfig, egui_ctx: egui::Context) -> Option<Self> {
        if !cfg.global_hotkeys_enabled {
            return None;
        }
        let manager = GlobalHotKeyManager::new().ok()?;
        let mut id_to_action = BTreeMap::new();
        let mut warnings = Vec::new();

        for action in [
            ShortcutAction::QuickLauncher,
            ShortcutAction::ClipboardManager,
        ] {
            let raw = cfg.binding_for(action);
            match parse_hotkey(raw) {
                Some(hk) => match manager.register(hk) {
                    Ok(()) => {
                        id_to_action.insert(hk.id(), action);
                    }
                    Err(_) => {
                        warnings.push(format!(
                            "Shortcut '{raw}' for {} is already used by another app. Change it in Settings → Shortcuts.",
                            action.display_name()
                        ));
                    }
                },
                None => {
                    warnings.push(format!(
                        "Unsupported hotkey format '{raw}' for {}",
                        action.display_name()
                    ));
                }
            }
        }

        let (tx, rx) = mpsc::channel();
        GlobalHotKeyEvent::set_event_handler(Some(move |ev: GlobalHotKeyEvent| {
            if ev.state == HotKeyState::Pressed {
                let _ = tx.send(ev);
                egui_ctx.request_repaint();
            }
        }));

        Some(Self {
            _manager: manager,
            id_to_action,
            rx,
            registered_warnings: warnings,
        })
    }

    pub fn poll(&self) -> Vec<ShortcutAction> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            if let Some(&act) = self.id_to_action.get(&ev.id) {
                out.push(act);
            }
        }
        out
    }
}

fn parse_hotkey(raw: &str) -> Option<HotKey> {
    if let Ok(hk) = HotKey::from_str(raw) {
        return Some(hk);
    }
    let norm = normalize_binding(raw);
    let mut mods = Modifiers::empty();
    let mut code = None;
    for part in norm.split('+') {
        match part {
            "alt" => mods |= Modifiers::ALT,
            "shift" => mods |= Modifiers::SHIFT,
            "cmd" => mods |= Modifiers::META,
            "ctrl" => mods |= Modifiers::CONTROL,
            "space" => code = Some(Code::Space),
            "k" => code = Some(Code::KeyK),
            "l" => code = Some(Code::KeyL),
            "e" => code = Some(Code::KeyE),
            "p" => code = Some(Code::KeyP),
            "d" => code = Some(Code::KeyD),
            "v" => code = Some(Code::KeyV),
            _ => return None,
        }
    }
    Some(HotKey::new(Some(mods), code?))
}

/// Lightweight throttled clipboard poller honoring password-manager & secret exclusions.
pub struct ClipboardWatcher {
    clipboard: Option<arboard::Clipboard>,
    last_poll: Instant,
    last_text: String,
}

impl ClipboardWatcher {
    pub fn new() -> Self {
        let mut clipboard = arboard::Clipboard::new().ok();
        // Seed existing clipboard text without recording pre-launch secrets or misattributing apps.
        let last_text = clipboard
            .as_mut()
            .and_then(|cb| cb.get_text().ok())
            .unwrap_or_default();
        Self {
            clipboard,
            last_poll: Instant::now(),
            last_text,
        }
    }

    pub fn poll_into(&mut self, store: &mut ClipboardStore) -> bool {
        if !store.settings.enabled || self.last_poll.elapsed() < Duration::from_millis(900) {
            return false;
        }
        self.last_poll = Instant::now();
        let Some(ref mut cb) = self.clipboard else {
            self.clipboard = arboard::Clipboard::new().ok();
            return false;
        };
        let Ok(text) = cb.get_text() else {
            return false;
        };
        if text.is_empty() || text == self.last_text {
            return false;
        }
        self.last_text = text.clone();
        let source_bid = frontmost_app_bundle_id();
        store.record_capture(text, ClipboardItemKind::Text, source_bid)
    }

    pub fn write_text(&mut self, text: &str) -> bool {
        if let Some(ref mut cb) = self.clipboard
            && cb.set_text(text.to_string()).is_ok()
        {
            self.last_text = text.to_string();
            return true;
        }
        false
    }
}
