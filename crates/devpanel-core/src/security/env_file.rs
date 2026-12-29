use crate::error::{DevPanelError, Result};
use crate::models::EnvEntryView;
use crate::security::secrets::MASK_BULLETS;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Classifies whether an environment variable name likely holds a secret.
pub fn is_secret_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    const MARKERS: &[&str] = &[
        "SECRET",
        "TOKEN",
        "PASSWORD",
        "PASSWD",
        "PASS",
        "API_KEY",
        "APIKEY",
        "PRIVATE_KEY",
        "ACCESS_KEY",
        "AUTH",
        "CREDENTIAL",
        "COOKIE",
        "DSN",
        "DATABASE_URL",
        "REDIS_URL",
        "MONGO_URI",
        "SMTP_PASS",
        "MAIL_PASS",
        "AWS_",
        "OPENAI_",
        "ANTHROPIC_",
        "GITHUB_TOKEN",
        "STRIPE_",
        "SLACK_",
        "APP_KEY",
        "JWT_",
        "SESSION_",
        "SIGNATURE",
        "ENCRYPTION",
        "MYSQL_PWD",
        "PGPASSWORD",
        "PRIVATE",
        "CERT",
    ];
    if upper.ends_with("_KEY") {
        return true;
    }
    MARKERS.iter().any(|m| upper.contains(m))
}

/// Parses `.env` content supporting comments, `export `, single/double quotes, and escaped newlines.
pub fn parse_env_content(content: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let lines: Vec<&str> = content.lines().collect();
    let mut idx = 0;

    while idx < lines.len() {
        let raw_line = lines[idx].trim();
        idx += 1;

        if raw_line.is_empty() || raw_line.starts_with('#') {
            continue;
        }
        let line = raw_line
            .strip_prefix("export ")
            .map(str::trim_start)
            .unwrap_or(raw_line);

        let Some((k, v_part)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        if key.is_empty() || !is_valid_env_key(key) {
            continue;
        }

        let v_trimmed = v_part.trim_start();
        let value = if let Some(rest) = v_trimmed.strip_prefix('"') {
            let mut acc = String::new();
            let mut cur = rest;
            loop {
                if let Some(end_idx) = find_unescaped_quote(cur, '"') {
                    acc.push_str(&cur[..end_idx]);
                    break;
                }
                acc.push_str(cur);
                if idx >= lines.len() {
                    break;
                }
                acc.push('\n');
                cur = lines[idx];
                idx += 1;
            }
            unescape_double_quoted(&acc)
        } else if let Some(rest) = v_trimmed.strip_prefix('\'') {
            let mut acc = String::new();
            let mut cur = rest;
            loop {
                if let Some(end_idx) = cur.find('\'') {
                    acc.push_str(&cur[..end_idx]);
                    break;
                }
                acc.push_str(cur);
                if idx >= lines.len() {
                    break;
                }
                acc.push('\n');
                cur = lines[idx];
                idx += 1;
            }
            acc
        } else {
            // Strip inline comment starting with whitespace + '#'
            let mut end = v_trimmed.len();
            let bytes = v_trimmed.as_bytes();
            for i in 0..bytes.len() {
                if bytes[i] == b'#' && i > 0 && bytes[i - 1].is_ascii_whitespace() {
                    end = i;
                    break;
                }
            }
            v_trimmed[..end].trim_end().to_string()
        };

        map.insert(key.to_string(), value);
    }

    map
}

fn is_valid_env_key(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn find_unescaped_quote(s: &str, quote: char) -> Option<usize> {
    let mut escaped = false;
    for (idx, ch) in s.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == quote {
            return Some(idx);
        }
    }
    None
}

fn unescape_double_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Loads an `.env` file and builds masked view entries suitable for UI display and redactor seeding.
pub fn load_env_file_views(path: &Path) -> Result<Vec<EnvEntryView>> {
    let content = fs::read_to_string(path).map_err(|source| DevPanelError::IoPath {
        path: path.to_owned(),
        source,
    })?;
    let parsed = parse_env_content(&content);
    let views = parsed
        .into_iter()
        .map(|(key, raw_value)| {
            let secret = is_secret_key(&key);
            let masked_value = if secret {
                if raw_value.is_empty() {
                    "(empty)".to_string()
                } else {
                    MASK_BULLETS.to_string()
                }
            } else {
                raw_value.clone()
            };
            EnvEntryView {
                key,
                is_secret: secret,
                masked_value,
                raw_value,
                source_file: path.to_owned(),
            }
        })
        .collect();
    Ok(views)
}

/// Returns candidate `.env` files in a project directory (non-recursive).
pub fn discover_env_files(project_root: &Path) -> Vec<std::path::PathBuf> {
    let candidates = [
        ".env",
        ".env.local",
        ".env.development",
        ".env.development.local",
    ];
    candidates
        .iter()
        .map(|name| project_root.join(name))
        .filter(|p| p.is_file())
        .collect()
}
