use regex::Regex;
use std::collections::HashSet;
use std::sync::{OnceLock, RwLock};

pub const REDACTED_MARKER: &str = "[REDACTED]";
pub const MASK_BULLETS: &str = "••••••••";

struct SecretPatterns {
    url_creds: Regex,
    bearer_header: Regex,
    basic_header: Regex,
    pem_block: Regex,
    aws_access_key: Regex,
    github_token: Regex,
    stripe_key: Regex,
    slack_token: Regex,
    openai_like: Regex,
    kv_assignment: Regex,
    cli_password_flag: Regex,
    jwt_token: Regex,
}

fn patterns() -> &'static SecretPatterns {
    static PATTERNS: OnceLock<SecretPatterns> = OnceLock::new();
    PATTERNS.get_or_init(|| SecretPatterns {
        url_creds: Regex::new(r"(?i)([a-z][a-z0-9+.-]*://[^:\s/@]+:)([^\s/]+)(@)").unwrap(),
        bearer_header: Regex::new(r"(?i)(authorization\s*[:=]\s*bearer\s+)([^\s,;'\x22]+)").unwrap(),
        basic_header: Regex::new(r"(?i)(authorization\s*[:=]\s*basic\s+)([^\s,;'\x22]+)").unwrap(),
        pem_block: Regex::new(
            r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
        )
        .unwrap(),
        aws_access_key: Regex::new(r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b").unwrap(),
        github_token: Regex::new(r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}\b|\bgithub_pat_[A-Za-z0-9_]{22,}\b").unwrap(),
        stripe_key: Regex::new(r"\b(?:sk|rk)_(?:live|test)_[A-Za-z0-9]{16,}\b").unwrap(),
        slack_token: Regex::new(r"\bxox[baprs]-[A-Za-z0-9-]{10,}\b").unwrap(),
        openai_like: Regex::new(r"\bsk-(?:proj-|ant-)?[A-Za-z0-9_-]{20,}\b").unwrap(),
        kv_assignment: Regex::new(
            r"(?i)\b((?:[A-Z0-9_]*(?:PASSWORD|PASSWD|SECRET|API_KEY|APIKEY|ACCESS_KEY|AUTH_TOKEN|PRIVATE_KEY|CLIENT_SECRET|DB_PASS|MYSQL_PWD|PGPASSWORD|TOKEN|CREDENTIAL|COOKIE|SESSION_SECRET))\s*[:=]\s*)(?:'([^']*)'|\x22([^\x22]*)\x22|([^\s;,&|\x22']+))",
        )
        .unwrap(),
        cli_password_flag: Regex::new(
            r"(?i)(--(?:password|passwd|token|api-key|secret|client-secret|auth)[=\s]+)('[^']*'|\x22[^\x22]*\x22|[^\s;|&]+)|(\s-p)([^\s;|&-][^\s;|&]*)",
        )
        .unwrap(),
        jwt_token: Regex::new(r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b").unwrap(),
    })
}

/// Shared secret redactor supporting both static pattern matching and dynamic known secret values.
#[derive(Debug, Default)]
pub struct SecretRedactor {
    dynamic_secrets: RwLock<HashSet<String>>,
}

impl SecretRedactor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a secret value (e.g. loaded from `.env`) to scrub wherever it appears.
    /// Very short values (< 4 chars) are skipped to avoid corrupting ordinary prose.
    pub fn register_secret(&self, value: impl Into<String>) {
        let v = value.into();
        if v.trim().len() >= 4
            && let Ok(mut set) = self.dynamic_secrets.write()
        {
            set.insert(v);
        }
    }

    pub fn register_many<I, S>(&self, values: I)
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        if let Ok(mut set) = self.dynamic_secrets.write() {
            for v in values {
                let s = v.into();
                if s.trim().len() >= 4 {
                    set.insert(s);
                }
            }
        }
    }

    /// Redacts both dynamic exact secret values and static secret patterns from `input`.
    pub fn redact(&self, input: &str) -> String {
        let mut out = redact_text(input);
        if let Ok(set) = self.dynamic_secrets.read()
            && !set.is_empty()
        {
            // Replace longer secrets first so substrings do not leave fragments.
            let mut ordered: Vec<&String> = set.iter().collect();
            ordered.sort_by_key(|s| std::cmp::Reverse(s.len()));
            for secret in ordered {
                if out.contains(secret.as_str()) {
                    out = out.replace(secret.as_str(), REDACTED_MARKER);
                }
            }
        }
        out
    }
}

/// Applies static secret-redaction rules to arbitrary text.
pub fn redact_text(input: &str) -> String {
    if input.is_empty() {
        return String::new();
    }
    let p = patterns();
    let mut s = p.pem_block.replace_all(input, REDACTED_MARKER).into_owned();
    s = p
        .url_creds
        .replace_all(&s, "${1}[REDACTED]${3}")
        .into_owned();
    s = p
        .bearer_header
        .replace_all(&s, "${1}[REDACTED]")
        .into_owned();
    s = p
        .basic_header
        .replace_all(&s, "${1}[REDACTED]")
        .into_owned();
    s = p
        .aws_access_key
        .replace_all(&s, REDACTED_MARKER)
        .into_owned();
    s = p.github_token.replace_all(&s, REDACTED_MARKER).into_owned();
    s = p.stripe_key.replace_all(&s, REDACTED_MARKER).into_owned();
    s = p.slack_token.replace_all(&s, REDACTED_MARKER).into_owned();
    s = p.openai_like.replace_all(&s, REDACTED_MARKER).into_owned();
    s = p.jwt_token.replace_all(&s, REDACTED_MARKER).into_owned();
    s = p
        .cli_password_flag
        .replace_all(&s, |caps: &regex::Captures<'_>| {
            if let Some(prefix) = caps.get(1) {
                format!("{}{}", prefix.as_str(), REDACTED_MARKER)
            } else if let Some(prefix) = caps.get(3) {
                format!("{}{}", prefix.as_str(), REDACTED_MARKER)
            } else {
                REDACTED_MARKER.to_string()
            }
        })
        .into_owned();
    s = p
        .kv_assignment
        .replace_all(&s, |caps: &regex::Captures<'_>| {
            let prefix = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            if caps.get(2).is_some() {
                format!("{prefix}'{REDACTED_MARKER}'")
            } else if caps.get(3).is_some() {
                format!("{prefix}\"{REDACTED_MARKER}\"")
            } else {
                format!("{prefix}{REDACTED_MARKER}")
            }
        })
        .into_owned();
    s
}

/// Returns `true` if redaction modified the string (meaning secret material was detected).
pub fn contains_secret(input: &str) -> bool {
    redact_text(input) != input
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_url_passwords_containing_at_sign() {
        let out = redact_text("postgres://admin:p@ss@word@127.0.0.1:5432/app");
        assert!(!out.contains("p@ss"));
        assert!(!out.contains("word@127"));
        assert!(out.contains(REDACTED_MARKER));
    }
}
