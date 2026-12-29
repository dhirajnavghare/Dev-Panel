//! Fast pure-Rust fuzzy string matcher with word-boundary, prefix, and usage-boost scoring.
//! Used across Quick Launcher, File Explorer, Application Manager, Process Manager, and Clipboard.

/// Scores `candidate` against `query`. Returns `None` when characters of `query`
/// do not appear in order within `candidate` (case-insensitive).
pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i64> {
    let q = query.trim();
    if q.is_empty() {
        return Some(0);
    }
    let q_chars: Vec<char> = q.to_lowercase().chars().collect();
    let c_orig: Vec<char> = candidate.chars().collect();
    let c_lower: Vec<char> = candidate.to_lowercase().chars().collect();

    if q_chars.len() > c_lower.len() {
        return None;
    }

    // Exact or prefix match gets a strong priority boost.
    let mut score: i64 = 0;
    let mut qi = 0usize;
    let mut prev_match: Option<usize> = None;

    for ci in 0..c_lower.len() {
        if qi == q_chars.len() {
            break;
        }
        if c_lower[ci] == q_chars[qi] {
            let mut bonus = 10i64;
            if ci == 0 {
                bonus += 25;
            } else {
                let prev = c_orig[ci - 1];
                let cur = c_orig[ci];
                if matches!(prev, '/' | '\\' | '-' | '_' | '.' | ' ' | ':') {
                    bonus += 18;
                } else if prev.is_lowercase() && cur.is_uppercase() {
                    // camelCase boundary
                    bonus += 14;
                }
            }
            if let Some(pm) = prev_match {
                if ci == pm + 1 {
                    bonus += 16; // contiguous run
                } else {
                    bonus -= ((ci - pm - 1) as i64).min(10);
                }
            }
            score += bonus;
            prev_match = Some(ci);
            qi += 1;
        }
    }

    if qi != q_chars.len() {
        return None;
    }

    // Prefer shorter, tighter matches.
    let len_penalty = (c_lower.len().saturating_sub(q_chars.len()) as i64).min(40);
    score -= len_penalty;

    // Exact substring match bonus.
    if candidate.to_lowercase().starts_with(&q.to_lowercase()) {
        score += 40;
    } else if candidate.to_lowercase().contains(&q.to_lowercase()) {
        score += 18;
    }

    Some(score)
}

/// Applies usage frequency bonus (logarithmic-like dampening) so frequently launched
/// items float naturally without overpowering exact matches.
pub fn score_with_usage(query: &str, candidate: &str, usage_count: u32) -> Option<i64> {
    let base = fuzzy_score(query, candidate)?;
    let boost = (usage_count.min(50) as i64) * 3;
    Some(base + boost)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_and_prefix_rank_higher_than_scattered() {
        let exact = fuzzy_score("dev", "DevPanel").unwrap();
        let scattered = fuzzy_score("dev", "my-default-env-viewer").unwrap();
        assert!(exact > scattered);
        assert!(fuzzy_score("xyz", "DevPanel").is_none());
        assert_eq!(fuzzy_score("", "anything"), Some(0));
    }

    #[test]
    fn camel_case_and_unicode_work() {
        assert!(fuzzy_score("dp", "DevPanel").is_some());
        assert!(fuzzy_score("caf", "Café Notes").is_some());
        assert!(score_with_usage("vs", "VS Code", 10) > score_with_usage("vs", "VS Code", 0));
    }
}
