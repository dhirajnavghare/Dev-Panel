use chrono::{DateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistorySource {
    Zsh,
    Bash,
    TerminalSession,
}

/// Single reconstructed shell history command kept strictly in memory.
#[derive(Debug, Clone)]
pub struct ParsedHistoryEntry {
    pub source: HistorySource,
    pub timestamp: Option<DateTime<Utc>>,
    pub command: String,
}

/// Decodes Zsh metafied bytes (`0x83` escape prefix followed by `byte ^ 0x20`).
///
/// Zsh stores history with Meta-encoded bytes (`Meta = 0x83`) for characters >= 0x80
/// as well as special control characters like NUL (`0x00`) or `0x83` itself.
/// Decoding byte-by-byte prevents UTF-8 corruption and preserves exact paths/commands.
pub fn decode_zsh_metafied(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x83 && i + 1 < bytes.len() {
            out.push(bytes[i + 1] ^ 0x20);
            i += 2;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

/// Parses raw Zsh history bytes (supporting extended history `: <ts>:<dur>;<cmd>`,
/// metafication decoding, and backslash-escaped multiline continuations).
pub fn parse_zsh_history_bytes(raw: &[u8], source: HistorySource) -> Vec<ParsedHistoryEntry> {
    let decoded = decode_zsh_metafied(raw);
    let text = String::from_utf8_lossy(&decoded);
    let mut entries = Vec::new();

    let mut current_ts: Option<DateTime<Utc>> = None;
    let mut current_cmd: Option<String> = None;

    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);

        if let Some(ref mut buf) = current_cmd {
            // Continuing a previous multiline command.
            if let Some(stripped) = strip_trailing_continuation(line) {
                buf.push('\n');
                buf.push_str(stripped);
            } else {
                buf.push('\n');
                buf.push_str(line);
                let finished = current_cmd.take().unwrap_or_default();
                if !finished.trim().is_empty() {
                    entries.push(ParsedHistoryEntry {
                        source,
                        timestamp: current_ts.take(),
                        command: finished,
                    });
                } else {
                    current_ts = None;
                }
            }
            continue;
        }

        if line.is_empty() {
            continue;
        }

        let (ts, body) = parse_zsh_extended_line(line);
        if let Some(stripped) = strip_trailing_continuation(body) {
            current_ts = ts;
            current_cmd = Some(stripped.to_string());
        } else if !body.trim().is_empty() {
            entries.push(ParsedHistoryEntry {
                source,
                timestamp: ts,
                command: body.to_string(),
            });
        }
    }

    if let Some(leftover) = current_cmd
        && !leftover.trim().is_empty()
    {
        entries.push(ParsedHistoryEntry {
            source,
            timestamp: current_ts,
            command: leftover,
        });
    }

    entries
}

/// Parses `: 1700000000:0;command` extended Zsh history prefix.
fn parse_zsh_extended_line(line: &str) -> (Option<DateTime<Utc>>, &str) {
    if let Some(rest) = line.strip_prefix(": ")
        && let Some((meta, cmd)) = rest.split_once(';')
    {
        let mut parts = meta.split(':');
        if let Some(ts_str) = parts.next()
            && let Ok(secs) = ts_str.trim().parse::<i64>()
            && let Some(dt) = Utc.timestamp_opt(secs, 0).single()
        {
            return (Some(dt), cmd);
        }
    }
    (None, line)
}

/// Parses Bash history bytes (supporting `#1700000000` timestamp lines and multiline continuations).
pub fn parse_bash_history_bytes(raw: &[u8]) -> Vec<ParsedHistoryEntry> {
    let text = String::from_utf8_lossy(raw);
    let mut entries = Vec::new();
    let mut pending_ts: Option<DateTime<Utc>> = None;
    let mut current_cmd: Option<String> = None;

    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);

        if let Some(ref mut buf) = current_cmd {
            if let Some(stripped) = strip_trailing_continuation(line) {
                buf.push('\n');
                buf.push_str(stripped);
            } else {
                buf.push('\n');
                buf.push_str(line);
                let finished = current_cmd.take().unwrap_or_default();
                if !finished.trim().is_empty() {
                    entries.push(ParsedHistoryEntry {
                        source: HistorySource::Bash,
                        timestamp: pending_ts.take(),
                        command: finished,
                    });
                }
            }
            continue;
        }

        if let Some(ts_part) = line.strip_prefix('#') {
            let trimmed = ts_part.trim();
            if !trimmed.is_empty()
                && trimmed.chars().all(|c| c.is_ascii_digit())
                && let Ok(secs) = trimmed.parse::<i64>()
            {
                pending_ts = Utc.timestamp_opt(secs, 0).single();
                continue;
            }
        }

        if line.trim().is_empty() {
            continue;
        }

        if let Some(stripped) = strip_trailing_continuation(line) {
            current_cmd = Some(stripped.to_string());
        } else {
            entries.push(ParsedHistoryEntry {
                source: HistorySource::Bash,
                timestamp: pending_ts.take(),
                command: line.to_string(),
            });
        }
    }

    if let Some(leftover) = current_cmd
        && !leftover.trim().is_empty()
    {
        entries.push(ParsedHistoryEntry {
            source: HistorySource::Bash,
            timestamp: pending_ts,
            command: leftover,
        });
    }

    entries
}

/// Checks for an unescaped trailing backslash continuation marker (`\`).
fn strip_trailing_continuation(line: &str) -> Option<&str> {
    let trailing_backslashes = line.bytes().rev().take_while(|&b| b == b'\\').count();
    if trailing_backslashes % 2 == 1 {
        Some(&line[..line.len() - 1])
    } else {
        None
    }
}
