//! Configurable global and in-app shortcut definitions with conflict detection.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Logical action triggered by a configurable DevPanel shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutAction {
    QuickLauncher,
    ClipboardManager,
    FileExplorer,
    ProcessManager,
    PortManager,
    Dashboard,
}

impl ShortcutAction {
    pub const ALL: [ShortcutAction; 6] = [
        ShortcutAction::QuickLauncher,
        ShortcutAction::ClipboardManager,
        ShortcutAction::FileExplorer,
        ShortcutAction::ProcessManager,
        ShortcutAction::PortManager,
        ShortcutAction::Dashboard,
    ];

    pub fn display_name(&self) -> &'static str {
        match self {
            ShortcutAction::QuickLauncher => "Global Quick Launcher",
            ShortcutAction::ClipboardManager => "Clipboard Manager",
            ShortcutAction::FileExplorer => "File Explorer",
            ShortcutAction::ProcessManager => "Process Manager",
            ShortcutAction::PortManager => "Port Manager",
            ShortcutAction::Dashboard => "DevPanel Dashboard",
        }
    }

    pub fn is_global_default(&self) -> bool {
        matches!(
            self,
            ShortcutAction::QuickLauncher | ShortcutAction::ClipboardManager
        )
    }

    pub fn default_binding(&self) -> &'static str {
        match self {
            ShortcutAction::QuickLauncher => "Alt+Space",
            ShortcutAction::ClipboardManager => "Alt+Shift+Space",
            ShortcutAction::FileExplorer => "Cmd+Shift+E",
            ShortcutAction::ProcessManager => "Cmd+Shift+P",
            ShortcutAction::PortManager => "Cmd+Shift+L",
            ShortcutAction::Dashboard => "Cmd+Shift+D",
        }
    }
}

/// Persisted shortcut configuration stored inside `config.toml` (`[shortcuts]`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortcutsConfig {
    #[serde(default = "default_true")]
    pub global_hotkeys_enabled: bool,
    #[serde(default = "default_bindings")]
    pub bindings: BTreeMap<ShortcutAction, String>,
}

fn default_true() -> bool {
    true
}

pub fn default_bindings() -> BTreeMap<ShortcutAction, String> {
    ShortcutAction::ALL
        .into_iter()
        .map(|a| (a, a.default_binding().to_string()))
        .collect()
}

impl Default for ShortcutsConfig {
    fn default() -> Self {
        Self {
            global_hotkeys_enabled: true,
            bindings: default_bindings(),
        }
    }
}

impl ShortcutsConfig {
    pub fn binding_for(&self, action: ShortcutAction) -> &str {
        self.bindings
            .get(&action)
            .map(String::as_str)
            .unwrap_or_else(|| action.default_binding())
    }

    /// Detects duplicate bindings across configured shortcuts or conflicts with built-in
    /// preserved DevPanel in-app shortcuts (`Cmd+K`, `Cmd+1..6`, `Cmd+O`, `Cmd+D`, `Cmd+L`,
    /// `Cmd+Shift+H`, `Cmd+R`, `Cmd+,`, `Cmd+Q`).
    pub fn detect_conflicts(&self) -> Vec<String> {
        const RESERVED: &[&str] = &[
            "cmd+k",
            "cmd+1",
            "cmd+2",
            "cmd+3",
            "cmd+4",
            "cmd+5",
            "cmd+6",
            "cmd+o",
            "cmd+d",
            "cmd+l",
            "cmd+shift+h",
            "cmd+r",
            "cmd+,",
            "cmd+q",
        ];
        let mut seen: BTreeMap<String, ShortcutAction> = BTreeMap::new();
        let mut warnings = Vec::new();

        for action in ShortcutAction::ALL {
            let norm = normalize_binding(self.binding_for(action));
            if norm.is_empty() {
                continue;
            }
            if RESERVED.contains(&norm.as_str()) {
                warnings.push(format!(
                    "'{}' ({}) conflicts with reserved DevPanel shortcut.",
                    self.binding_for(action),
                    action.display_name()
                ));
            }
            if let Some(prev) = seen.insert(norm.clone(), action) {
                warnings.push(format!(
                    "'{}' is assigned to both {} and {}.",
                    self.binding_for(action),
                    prev.display_name(),
                    action.display_name()
                ));
            }
        }
        warnings
    }
}

pub fn normalize_binding(raw: &str) -> String {
    let mut parts: Vec<String> = raw
        .split('+')
        .map(|part| match part.trim().to_lowercase().as_str() {
            "option" | "opt" => "alt".to_string(),
            "command" | "super" | "meta" | "⌘" => "cmd".to_string(),
            "control" | "ctrl" => "ctrl".to_string(),
            "⇧" => "shift".to_string(),
            "⌥" => "alt".to_string(),
            other => other.to_string(),
        })
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() <= 1 {
        return parts.join("+");
    }
    let key = parts.pop().unwrap_or_default();
    parts.sort();
    parts.dedup();
    parts.push(key);
    parts.join("+")
}

/// Complete read-only shortcut reference combining preserved and new shortcuts.
pub fn shortcut_reference() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (
            "Global",
            "⌥ Space",
            "Quick Launcher (fuzzy search everywhere)",
        ),
        ("Global", "⌥ ⇧ Space", "Clipboard Manager"),
        ("Navigation", "⌘ K", "In-app Command Palette"),
        ("Navigation", "⌘ ⇧ D", "Dashboard Overview"),
        ("Navigation", "⌘ ⇧ E", "File Explorer"),
        ("Navigation", "⌘ ⇧ P", "Process Manager"),
        ("Navigation", "⌘ ⇧ L", "Port Manager"),
        ("Navigation", "⌘ 1..6", "Quick switch core screens"),
        ("Projects", "⌘ O", "Add Project Folder…"),
        ("Logs", "⌘ D", "Toggle Output Drawer"),
        ("Logs", "⌘ L", "Live Merged Logs"),
        ("Health", "⌘ ⇧ H", "Health Doctor Diagnostics"),
        ("General", "⌘ R", "Refresh status"),
        ("General", "⌘ ,", "Settings"),
        ("General", "⌘ Q", "Quit (Stop All / Detach prompt)"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_have_zero_conflicts() {
        let cfg = ShortcutsConfig::default();
        assert!(cfg.detect_conflicts().is_empty());
    }

    #[test]
    fn detects_duplicate_and_reserved_conflicts() {
        let mut cfg = ShortcutsConfig::default();
        cfg.bindings
            .insert(ShortcutAction::FileExplorer, "Cmd+K".into());
        cfg.bindings
            .insert(ShortcutAction::PortManager, "Alt+Space".into());
        let c = cfg.detect_conflicts();
        assert!(c.len() >= 2);

        // Modifier order normalization treats Shift+Cmd+K and Cmd+Shift+K identically.
        let mut cfg2 = ShortcutsConfig::default();
        cfg2.bindings
            .insert(ShortcutAction::FileExplorer, "Shift+Cmd+J".into());
        cfg2.bindings
            .insert(ShortcutAction::PortManager, "Cmd+Shift+J".into());
        assert!(!cfg2.detect_conflicts().is_empty());
    }
}
