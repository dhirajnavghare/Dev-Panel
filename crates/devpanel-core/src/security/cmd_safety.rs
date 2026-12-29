use crate::error::{DevPanelError, Result};
use regex::Regex;
use std::sync::OnceLock;

/// Outcome of analyzing a command string for destructive, privileged, or injection patterns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SafetyVerdict {
    Safe,
    /// Requires heightened attention in review UI, not unconditionally blocked.
    Caution(Vec<String>),
    /// Unconditionally blocked from automatic execution or history import.
    Blocked(Vec<String>),
}

impl SafetyVerdict {
    pub fn is_blocked(&self) -> bool {
        matches!(self, SafetyVerdict::Blocked(_))
    }

    pub fn reasons(&self) -> &[String] {
        match self {
            SafetyVerdict::Safe => &[],
            SafetyVerdict::Caution(r) | SafetyVerdict::Blocked(r) => r.as_slice(),
        }
    }
}

struct SafetyRules {
    privileged: Vec<(Regex, &'static str)>,
    destructive: Vec<(Regex, &'static str)>,
    caution: Vec<(Regex, &'static str)>,
}

fn rules() -> &'static SafetyRules {
    static RULES: OnceLock<SafetyRules> = OnceLock::new();
    RULES.get_or_init(|| SafetyRules {
        privileged: vec![
            (Regex::new(r"(?i)(?:^|[;&|(\s])sudo(?:\s|$)").unwrap(), "Privileged escalation via sudo is blocked"),
            (Regex::new(r"(?i)(?:^|[;&|(\s])doas(?:\s|$)").unwrap(), "Privileged escalation via doas is blocked"),
            (Regex::new(r"(?i)(?:^|[;&|(\s])su\s+(?:-|root\b)").unwrap(), "Switching to privileged user via su is blocked"),
            (Regex::new(r"(?i)(?:^|[;&|(\s])pkexec(?:\s|$)").unwrap(), "Privileged execution via pkexec is blocked"),
            (Regex::new(r"(?i)(?:^|[;&|(\s])dscl\s+").unwrap(), "Directory Service modification is blocked"),
            (Regex::new(r"(?i)(?:^|[;&|(\s])chown\s+-R\s+root").unwrap(), "Recursive root ownership change is blocked"),
        ],
        destructive: vec![
            (Regex::new(r"(?i)\brm\s+-[a-z]*r[a-z]*f[a-z]*\s+(?:/\s*$|/\*|~|\$HOME|/Users\b|/System\b|/Library\b|/Applications\b|/opt\b|\.\.\s*$)").unwrap(), "Recursive forced deletion targeting system/home path is blocked"),
            (Regex::new(r"(?i)\brm\s+-[a-z]*f[a-z]*r[a-z]*\s+(?:/\s*$|/\*|~|\$HOME|/Users\b|/System\b|/Library\b|/Applications\b|/opt\b|\.\.\s*$)").unwrap(), "Recursive forced deletion targeting system/home path is blocked"),
            (Regex::new(r"(?i)\brm\s+--no-preserve-root\b").unwrap(), "rm --no-preserve-root is blocked"),
            (Regex::new(r"(?i)\bdd\s+if=").unwrap(), "Raw disk write command (dd) is blocked"),
            (Regex::new(r"(?i)\bmkfs(?:\.[a-z0-9]+)?\b").unwrap(), "Filesystem format command (mkfs) is blocked"),
            (Regex::new(r"(?i)\bdiskutil\s+(?:erase|partition|zeroDisk|secureErase)").unwrap(), "Destructive diskutil operation is blocked"),
            (Regex::new(r"(?i)\bchmod\s+-R\s+777\s+/").unwrap(), "Recursive chmod 777 on root is blocked"),
            (Regex::new(r"(?i)(?:curl|wget)\b[^|]*\|\s*(?:sh|bash|zsh|dash)\b").unwrap(), "Piping remote script directly to shell is blocked"),
            (Regex::new(r"(?i)(?:^|[;&|(\s])(?:shutdown|reboot|halt|poweroff)(?:\s|$)").unwrap(), "System power command is blocked"),
            (Regex::new(r"(?i):\s*\(\s*\)\s*\{\s*:\s*\|\s*:\s*&").unwrap(), "Fork bomb pattern is blocked"),
            (Regex::new(r"(?i)\bkillall\s+-9\b").unwrap(), "Indiscriminate killall -9 is blocked"),
            (Regex::new(r"(?i)\bpkill\s+-9\s+-f\b").unwrap(), "Indiscriminate pkill -9 -f is blocked"),
            (Regex::new(r"(?i)\bDROP\s+(?:DATABASE|SCHEMA)\b").unwrap(), "Destructive DROP DATABASE/SCHEMA statement is blocked"),
            (Regex::new(r"(?i)\bgit\s+push\s+.*--force(?:-with-lease)?\b").unwrap(), "Force push detected"),
            (Regex::new(r"(?i)\bgit\s+reset\s+--hard\b").unwrap(), "Destructive git reset --hard detected"),
            (Regex::new(r"(?i)\bgit\s+clean\s+-[a-z]*f[a-z]*d").unwrap(), "Destructive git clean -fd detected"),
            (Regex::new(r"(?i)\btruncate\s+-s\s*0\s+/").unwrap(), "Truncating system file is blocked"),
            (Regex::new(r"(?i)\blaunchctl\s+bootout\s+system/").unwrap(), "Unloading system LaunchDaemon is blocked"),
        ],
        caution: vec![
            (Regex::new(r"(?i)\brm\s+-[a-z]*r").unwrap(), "Recursive file removal command"),
            (Regex::new(r"(?i)\b(?:npm|pnpm|yarn|bun)\s+publish\b").unwrap(), "Package publish command"),
            (Regex::new(r"(?i)\bcargo\s+publish\b").unwrap(), "Crate publish command"),
            (Regex::new(r"(?i)\bdocker\s+(?:system\s+prune|volume\s+prune|compose\s+down\s+-v)").unwrap(), "Docker prune or volume removal"),
            (Regex::new(r"(?i)\b(?:curl|wget)\b").unwrap(), "Network download command"),
            (Regex::new(r"(?i)\bmigrate:fresh\b|\bdb:wipe\b").unwrap(), "Database reset command"),
            (Regex::new(r"[;&|`$]").unwrap(), "Contains shell control metacharacters"),
        ],
    })
}

/// Analyzes a command line for privileged escalation or destructive behavior.
pub fn analyze_command(cmd_line: &str) -> SafetyVerdict {
    if cmd_line.contains('\0') {
        return SafetyVerdict::Blocked(vec!["Null byte in command is forbidden".into()]);
    }
    let r = rules();
    let mut blocked = Vec::new();
    for (re, msg) in &r.privileged {
        if re.is_match(cmd_line) {
            blocked.push((*msg).to_string());
        }
    }
    for (re, msg) in &r.destructive {
        if re.is_match(cmd_line) {
            blocked.push((*msg).to_string());
        }
    }
    if !blocked.is_empty() {
        return SafetyVerdict::Blocked(blocked);
    }
    let mut caution = Vec::new();
    for (re, msg) in &r.caution {
        if re.is_match(cmd_line) {
            caution.push((*msg).to_string());
        }
    }
    if !caution.is_empty() {
        SafetyVerdict::Caution(caution)
    } else {
        SafetyVerdict::Safe
    }
}

/// Rejects blocked commands before execution or import.
pub fn enforce_command_allowed(cmd_line: &str) -> Result<()> {
    match analyze_command(cmd_line) {
        SafetyVerdict::Blocked(reasons) => Err(DevPanelError::CommandBlocked(reasons.join("; "))),
        _ => Ok(()),
    }
}

/// Validates that a single argv executable or argument does not contain null bytes.
pub fn validate_argv(command: &str, args: &[String]) -> Result<()> {
    if command.trim().is_empty() {
        return Err(DevPanelError::Validation("Command cannot be empty".into()));
    }
    if command.contains('\0') {
        return Err(DevPanelError::Security(
            "Null byte forbidden in command".into(),
        ));
    }
    for arg in args {
        if arg.contains('\0') {
            return Err(DevPanelError::Security(
                "Null byte forbidden in command argument".into(),
            ));
        }
    }
    Ok(())
}

/// Validates an identifier used in IPC/URLs/filenames to block injection or traversal.
pub fn validate_safe_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > 128 {
        return Err(DevPanelError::Validation(
            "Invalid identifier length".into(),
        ));
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        || id.contains("..")
    {
        return Err(DevPanelError::Security(format!(
            "Unsafe characters in identifier '{id}'"
        )));
    }
    Ok(())
}
