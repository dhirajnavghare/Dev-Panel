use crate::models::{LogEntry, LogStream, RgbColor, StyledSpan};
use crate::security::SecretRedactor;
use chrono::Utc;
use regex::Regex;
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use vte::{Params, Parser, Perform};

/// Query parameters for bounded, filtered, merged chronological log retrieval.
#[derive(Debug, Clone, Default)]
pub struct LogQuery {
    pub service_ids: Option<Vec<String>>,
    pub stream: Option<LogStream>,
    pub search: Option<String>,
    pub use_regex: bool,
    pub limit: usize,
    pub offset: usize,
}

/// Bounded in-memory log store with per-service ring buffers, merged chronological indexing,
/// ANSI span parsing, and mandatory secret redaction prior to storage.
pub struct LogStore {
    max_per_service: usize,
    max_merged: usize,
    seq: AtomicU64,
    per_service: RwLock<BTreeMap<String, VecDeque<LogEntry>>>,
    merged: RwLock<VecDeque<LogEntry>>,
    redactor: Arc<SecretRedactor>,
}

impl LogStore {
    pub fn new(max_per_service: usize, redactor: Arc<SecretRedactor>) -> Self {
        let max_per_service = max_per_service.max(100);
        let max_merged = (max_per_service.saturating_mul(4)).min(50_000);
        Self {
            max_per_service,
            max_merged,
            seq: AtomicU64::new(1),
            per_service: RwLock::new(BTreeMap::new()),
            merged: RwLock::new(VecDeque::with_capacity(max_merged.min(4096))),
            redactor,
        }
    }

    pub fn push(
        &self,
        service_id: &str,
        service_name: &str,
        stream: LogStream,
        raw_line: &str,
    ) -> LogEntry {
        // Redact secrets BEFORE parsing or storing in memory.
        let redacted_raw = self.redactor.redact(raw_line);
        let (spans, plain) = parse_ansi_line(&redacted_raw);
        let entry = LogEntry {
            seq: self.seq.fetch_add(1, Ordering::Relaxed),
            timestamp: Utc::now(),
            service_id: service_id.to_string(),
            service_name: service_name.to_string(),
            stream,
            plain,
            spans,
        };

        if let Ok(mut map) = self.per_service.write() {
            let buf = map
                .entry(service_id.to_string())
                .or_insert_with(|| VecDeque::with_capacity(self.max_per_service.min(1024)));
            if buf.len() >= self.max_per_service {
                buf.pop_front();
            }
            buf.push_back(entry.clone());
        }

        if let Ok(mut merged) = self.merged.write() {
            if merged.len() >= self.max_merged {
                merged.pop_front();
            }
            merged.push_back(entry.clone());
        }

        entry
    }

    pub fn clear_service(&self, service_id: &str) {
        if let Ok(mut map) = self.per_service.write() {
            map.remove(service_id);
        }
        if let Ok(mut merged) = self.merged.write() {
            merged.retain(|e| e.service_id != service_id);
        }
    }

    pub fn clear_all(&self) {
        if let Ok(mut map) = self.per_service.write() {
            map.clear();
        }
        if let Ok(mut merged) = self.merged.write() {
            merged.clear();
        }
    }

    /// Queries either a single service or merged chronological entries, newest-bounded.
    /// Returns matching entries in chronological order (oldest -> newest).
    pub fn query(&self, q: &LogQuery) -> Vec<LogEntry> {
        let limit = q.limit.clamp(1, 2_000);
        let regex = if q.use_regex {
            q.search
                .as_deref()
                .filter(|s| !s.is_empty())
                .and_then(|pat| Regex::new(&format!("(?i){pat}")).ok())
        } else {
            None
        };
        let substr = if !q.use_regex {
            q.search
                .as_deref()
                .filter(|s| !s.is_empty())
                .map(|s| s.to_lowercase())
        } else {
            None
        };

        let matches = |entry: &LogEntry| -> bool {
            if let Some(stream) = q.stream
                && entry.stream != stream
            {
                return false;
            }
            if let Some(ref ids) = q.service_ids
                && !ids.is_empty()
                && !ids.iter().any(|id| id == &entry.service_id)
            {
                return false;
            }
            if let Some(ref re) = regex {
                if !re.is_match(&entry.plain) && !re.is_match(&entry.service_name) {
                    return false;
                }
            } else if let Some(ref needle) = substr
                && !entry.plain.to_lowercase().contains(needle)
                && !entry.service_name.to_lowercase().contains(needle)
            {
                return false;
            }
            true
        };

        // Fast path for single-service query
        if let Some(ref ids) = q.service_ids
            && ids.len() == 1
        {
            if let Ok(map) = self.per_service.read()
                && let Some(buf) = map.get(&ids[0])
            {
                let mut matched: Vec<LogEntry> = buf
                    .iter()
                    .rev()
                    .filter(|e| matches(e))
                    .skip(q.offset)
                    .take(limit)
                    .cloned()
                    .collect();
                matched.reverse();
                return matched;
            }
            return Vec::new();
        }

        if let Ok(merged) = self.merged.read() {
            let mut matched: Vec<LogEntry> = merged
                .iter()
                .rev()
                .filter(|e| matches(e))
                .skip(q.offset)
                .take(limit)
                .cloned()
                .collect();
            matched.reverse();
            return matched;
        }
        Vec::new()
    }

    pub fn service_line_count(&self, service_id: &str) -> usize {
        self.per_service
            .read()
            .ok()
            .and_then(|m| m.get(service_id).map(VecDeque::len))
            .unwrap_or(0)
    }

    pub fn total_merged_count(&self) -> usize {
        self.merged.read().map(|m| m.len()).unwrap_or(0)
    }
}

#[derive(Default)]
struct AnsiState {
    fg: Option<RgbColor>,
    bg: Option<RgbColor>,
    bold: bool,
    dim: bool,
    italic: bool,
    underline: bool,
    reverse: bool,
    current_text: String,
    spans: Vec<StyledSpan>,
}

impl AnsiState {
    fn flush(&mut self) {
        if self.current_text.is_empty() {
            return;
        }
        let (fg, bg) = if self.reverse {
            (self.bg.clone(), self.fg.clone())
        } else {
            (self.fg.clone(), self.bg.clone())
        };
        self.spans.push(StyledSpan {
            text: std::mem::take(&mut self.current_text),
            fg,
            bg,
            bold: self.bold,
            dim: self.dim,
            italic: self.italic,
            underline: self.underline,
        });
    }

    fn reset(&mut self) {
        self.fg = None;
        self.bg = None;
        self.bold = false;
        self.dim = false;
        self.italic = false;
        self.underline = false;
        self.reverse = false;
    }

    fn apply_sgr(&mut self, params: &Params) {
        let flat: Vec<u16> = params.iter().flat_map(|sub| sub.iter().copied()).collect();
        if flat.is_empty() {
            self.flush();
            self.reset();
            return;
        }

        let mut i = 0;
        while i < flat.len() {
            let code = flat[i];
            match code {
                0 => {
                    self.flush();
                    self.reset();
                }
                1 => {
                    self.flush();
                    self.bold = true;
                }
                2 => {
                    self.flush();
                    self.dim = true;
                }
                3 => {
                    self.flush();
                    self.italic = true;
                }
                4 => {
                    self.flush();
                    self.underline = true;
                }
                7 => {
                    self.flush();
                    self.reverse = true;
                }
                22 => {
                    self.flush();
                    self.bold = false;
                    self.dim = false;
                }
                23 => {
                    self.flush();
                    self.italic = false;
                }
                24 => {
                    self.flush();
                    self.underline = false;
                }
                27 => {
                    self.flush();
                    self.reverse = false;
                }
                30..=37 => {
                    self.flush();
                    self.fg = Some(ansi16_color(code - 30, false));
                }
                39 => {
                    self.flush();
                    self.fg = None;
                }
                40..=47 => {
                    self.flush();
                    self.bg = Some(ansi16_color(code - 40, false));
                }
                49 => {
                    self.flush();
                    self.bg = None;
                }
                90..=97 => {
                    self.flush();
                    self.fg = Some(ansi16_color(code - 90, true));
                }
                100..=107 => {
                    self.flush();
                    self.bg = Some(ansi16_color(code - 100, true));
                }
                38 | 48 => {
                    let is_fg = code == 38;
                    if let Some(&mode) = flat.get(i + 1) {
                        if mode == 5 {
                            if let Some(&idx) = flat.get(i + 2) {
                                self.flush();
                                let col = ansi256_color(idx as u8);
                                if is_fg {
                                    self.fg = Some(col);
                                } else {
                                    self.bg = Some(col);
                                }
                                i += 2;
                            }
                        } else if mode == 2
                            && let (Some(&r), Some(&g), Some(&b)) =
                                (flat.get(i + 2), flat.get(i + 3), flat.get(i + 4))
                        {
                            self.flush();
                            let col = RgbColor {
                                r: r.min(255) as u8,
                                g: g.min(255) as u8,
                                b: b.min(255) as u8,
                            };
                            if is_fg {
                                self.fg = Some(col);
                            } else {
                                self.bg = Some(col);
                            }
                            i += 4;
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }
}

impl Perform for AnsiState {
    fn print(&mut self, c: char) {
        self.current_text.push(c);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            b'\t' => self.current_text.push('\t'),
            b'\r' => {} // ignore carriage return for clean line rendering
            _ => {}
        }
    }

    fn csi_dispatch(
        &mut self,
        params: &Params,
        _intermediates: &[u8],
        _ignore: bool,
        action: char,
    ) {
        if action == 'm' {
            self.apply_sgr(params);
        }
    }
}

/// Parses a single ANSI-decorated log line into styled spans and ANSI-stripped plain text.
pub fn parse_ansi_line(input: &str) -> (Vec<StyledSpan>, String) {
    // Fast path: bypass VT parser when line contains no escape or carriage-return bytes.
    let bytes = input.as_bytes();
    if !bytes.contains(&0x1b) && !bytes.contains(&b'\r') {
        let plain = input.to_string();
        return (
            vec![StyledSpan {
                text: plain.clone(),
                ..Default::default()
            }],
            plain,
        );
    }
    let mut parser = Parser::new();
    let mut state = AnsiState::default();
    parser.advance(&mut state, bytes);
    state.flush();

    let plain: String = state.spans.iter().map(|s| s.text.as_str()).collect();
    if state.spans.is_empty() {
        (
            vec![StyledSpan {
                text: String::new(),
                ..Default::default()
            }],
            plain,
        )
    } else {
        (state.spans, plain)
    }
}

fn ansi16_color(idx: u16, bright: bool) -> RgbColor {
    let (r, g, b) = match (idx, bright) {
        (0, false) => (40, 44, 52),
        (1, false) => (224, 108, 117),
        (2, false) => (152, 195, 121),
        (3, false) => (229, 192, 123),
        (4, false) => (97, 175, 239),
        (5, false) => (198, 120, 221),
        (6, false) => (86, 182, 194),
        (7, false) => (205, 214, 224),
        (0, true) => (92, 99, 112),
        (1, true) => (244, 135, 145),
        (2, true) => (181, 224, 152),
        (3, true) => (247, 216, 148),
        (4, true) => (130, 199, 255),
        (5, true) => (219, 156, 240),
        (6, true) => (122, 212, 224),
        _ => (245, 247, 250),
    };
    RgbColor { r, g, b }
}

fn ansi256_color(n: u8) -> RgbColor {
    match n {
        0..=7 => ansi16_color(u16::from(n), false),
        8..=15 => ansi16_color(u16::from(n - 8), true),
        16..=231 => {
            let v = n - 16;
            let r = v / 36;
            let g = (v % 36) / 6;
            let b = v % 6;
            let map = |c: u8| if c == 0 { 0 } else { 55 + c * 40 };
            RgbColor {
                r: map(r),
                g: map(g),
                b: map(b),
            }
        }
        _ => {
            let shade = 8 + (n - 232) * 10;
            RgbColor {
                r: shade,
                g: shade,
                b: shade,
            }
        }
    }
}
