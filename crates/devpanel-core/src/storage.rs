//! Cancellable Storage Analyzer & Developer Cache Cleanup (`storage_service`).
//!
//! - Incremental, symlink-loop safe (`follow_links(false)`), skips inaccessible dirs.
//! - Computes treemap layout rects, top large files/dirs, duplicates (size → partial SHA-256
//!   → full SHA-256), empty dirs, and developer cache categories.
//! - Never auto-deletes files; Trash-first with explicit confirmation.

use crate::error::{DevPanelError, Result};
use crate::macos_native::move_to_trash;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageItem {
    pub path: PathBuf,
    pub name: String,
    pub size_bytes: u64,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub hash_prefix: String,
    pub file_size: u64,
    pub paths: Vec<PathBuf>,
    pub recoverable_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevCacheCandidate {
    pub category: String,
    pub path: PathBuf,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TreemapRect {
    pub label: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    /// Normalized `[x, y, w, h]` in `0.0..=1.0`.
    pub rect: [f32; 4],
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StorageReport {
    pub root: PathBuf,
    pub total_bytes: u64,
    pub total_files: usize,
    pub total_dirs: usize,
    pub skipped_inaccessible: usize,
    pub cancelled: bool,
    pub large_files: Vec<StorageItem>,
    pub large_dirs: Vec<StorageItem>,
    pub treemap: Vec<TreemapRect>,
    pub duplicates: Vec<DuplicateGroup>,
    pub empty_dirs: Vec<PathBuf>,
    pub dev_caches: Vec<DevCacheCandidate>,
}

/// Scans `root` safely and incrementally, honoring `cancel`.
pub fn scan_storage(root: &Path, max_depth: usize, cancel: &Arc<AtomicBool>) -> StorageReport {
    let mut report = StorageReport {
        root: root.to_owned(),
        ..Default::default()
    };
    if !root.exists() {
        return report;
    }

    let mut dir_sizes: HashMap<PathBuf, u64> = HashMap::new();
    let mut file_items: Vec<StorageItem> = Vec::new();
    let mut size_buckets: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    let mut dev_caches: Vec<DevCacheCandidate> = Vec::new();
    let mut seen_cache_roots: Vec<PathBuf> = Vec::new();
    let mut non_empty_dirs: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    let mut all_dirs: Vec<PathBuf> = Vec::new();

    for entry_res in WalkDir::new(root)
        .max_depth(max_depth)
        .follow_links(false)
        .into_iter()
    {
        if cancel.load(Ordering::Relaxed) {
            report.cancelled = true;
            break;
        }
        let Ok(entry) = entry_res else {
            report.skipped_inaccessible += 1;
            continue;
        };
        let path = entry.path().to_owned();
        if let Some(parent) = path.parent() {
            non_empty_dirs.insert(parent.to_owned());
        }

        if entry.file_type().is_dir() {
            report.total_dirs += 1;
            if entry.depth() > 0 {
                all_dirs.push(path.clone());
            }
            if let Some(cat) = classify_dev_cache_dir(&path)
                && !seen_cache_roots.iter().any(|r| path.starts_with(r))
            {
                seen_cache_roots.push(path.clone());
                dev_caches.push(DevCacheCandidate {
                    category: cat.to_string(),
                    path,
                    size_bytes: 0,
                });
            }
            continue;
        }

        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            report.skipped_inaccessible += 1;
            continue;
        };
        let len = meta.len();
        report.total_files += 1;
        report.total_bytes = report.total_bytes.saturating_add(len);

        // Accumulate into ancestor directory sizes inside `root`.
        let mut cur = path.parent();
        while let Some(d) = cur {
            if !d.starts_with(root) {
                break;
            }
            *dir_sizes.entry(d.to_owned()).or_insert(0) += len;
            if d == root {
                break;
            }
            cur = d.parent();
        }

        if len >= 1024 * 1024 {
            file_items.push(StorageItem {
                name: entry.file_name().to_string_lossy().into_owned(),
                path: path.clone(),
                size_bytes: len,
                is_dir: false,
            });
        }
        // Only hash non-trivial files (≥ 4 KB) for duplicate detection.
        if (4 * 1024..=256 * 1024 * 1024).contains(&len) {
            size_buckets.entry(len).or_default().push(path);
        }
    }

    file_items.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));
    file_items.truncate(40);
    report.large_files = file_items;

    let mut top_dirs: Vec<StorageItem> = dir_sizes
        .iter()
        .filter(|(p, _)| *p != root)
        .map(|(p, &sz)| StorageItem {
            name: p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.to_string_lossy().into_owned()),
            path: p.clone(),
            size_bytes: sz,
            is_dir: true,
        })
        .collect();
    top_dirs.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));
    top_dirs.truncate(30);
    report.large_dirs = top_dirs;

    // Immediate children treemap (clean slice-and-dice layout).
    let mut children: Vec<(String, PathBuf, u64)> = Vec::new();
    if let Ok(read) = fs::read_dir(root) {
        for e in read.flatten() {
            let p = e.path();
            let sz = if p.is_dir() {
                dir_sizes.get(&p).copied().unwrap_or(0)
            } else {
                fs::metadata(&p).map(|m| m.len()).unwrap_or(0)
            };
            if sz > 0 {
                children.push((e.file_name().to_string_lossy().into_owned(), p, sz));
            }
        }
    }
    children.sort_by_key(|a| std::cmp::Reverse(a.2));
    children.truncate(16);
    report.treemap = build_treemap_rects(&children);

    // Fill dev cache sizes.
    for dc in &mut dev_caches {
        dc.size_bytes = dir_sizes.get(&dc.path).copied().unwrap_or(0);
    }
    dev_caches.retain(|c| c.size_bytes > 0);
    dev_caches.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));
    report.dev_caches = dev_caches;

    // Empty directories (verify directly via read_dir so dirs at max_depth are never falsely reported empty).
    let mut empty: Vec<PathBuf> = all_dirs
        .into_iter()
        .filter(|d| !non_empty_dirs.contains(d))
        .filter(|d| {
            fs::read_dir(d)
                .map(|mut it| it.next().is_none())
                .unwrap_or(false)
        })
        .collect();
    empty.truncate(50);
    report.empty_dirs = empty;

    // Duplicates (skip if cancelled).
    if !report.cancelled {
        report.duplicates = find_duplicates_from_buckets(size_buckets, cancel);
    }
    report
}

fn classify_dev_cache_dir(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?;
    let s = path.to_string_lossy();
    match name {
        "node_modules" => Some("node_modules"),
        "target" if path.parent().is_some_and(|p| p.join("Cargo.toml").exists()) => {
            Some("Rust target")
        }
        "DerivedData" if s.contains("Xcode") => Some("Xcode DerivedData"),
        "repository" if s.contains(".m2") => Some("Maven repository cache"),
        "caches" if s.contains(".gradle") => Some("Gradle caches"),
        "dist" | "build" | ".next" => Some("Build artifacts"),
        _ => None,
    }
}

fn find_duplicates_from_buckets(
    buckets: HashMap<u64, Vec<PathBuf>>,
    cancel: &Arc<AtomicBool>,
) -> Vec<DuplicateGroup> {
    let mut groups = Vec::new();
    for (file_size, paths) in buckets {
        if paths.len() < 2 {
            continue;
        }
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        // Pass 1: 4KB prefix hash.
        let mut partial: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
        for p in paths {
            if let Ok(h) = hash_file_prefix(&p, 4096) {
                partial.entry(h).or_default().push(p);
            }
        }
        // Pass 2: full SHA-256 only for prefix collisions.
        for (_, cand) in partial {
            if cand.len() < 2 {
                continue;
            }
            let mut full: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
            for p in cand {
                if let Ok(h) = hash_file_full(&p) {
                    full.entry(h).or_default().push(p);
                }
            }
            for (h, dup_paths) in full {
                if dup_paths.len() >= 2 {
                    let recoverable = file_size.saturating_mul((dup_paths.len() - 1) as u64);
                    groups.push(DuplicateGroup {
                        hash_prefix: h[..12.min(h.len())].to_string(),
                        file_size,
                        paths: dup_paths,
                        recoverable_bytes: recoverable,
                    });
                }
            }
        }
    }
    groups.sort_by_key(|a| std::cmp::Reverse(a.recoverable_bytes));
    groups.truncate(25);
    groups
}

fn hash_file_prefix(path: &Path, limit: usize) -> Result<String> {
    let mut f = File::open(path)?;
    let mut buf = vec![0u8; limit];
    let n = f.read(&mut buf)?;
    let mut h = Sha256::new();
    h.update(&buf[..n]);
    Ok(hex::encode(h.finalize()))
}

fn hash_file_full(path: &Path) -> Result<String> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 32 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

/// Generates clean alternating slice-and-dice treemap rectangles normalized to `0..=1`.
fn build_treemap_rects(items: &[(String, PathBuf, u64)]) -> Vec<TreemapRect> {
    let total: u64 = items.iter().map(|(_, _, s)| *s).sum();
    if total == 0 || items.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(items.len());
    let (mut x, mut y, mut w, mut h) = (0.0f32, 0.0f32, 1.0f32, 1.0f32);
    let mut remaining = total as f32;

    for (label, path, size) in items {
        let frac = (*size as f32 / remaining).clamp(0.0, 1.0);
        if w >= h {
            let rw = w * frac;
            out.push(TreemapRect {
                label: label.clone(),
                path: path.clone(),
                size_bytes: *size,
                rect: [x, y, rw, h],
            });
            x += rw;
            w = (w - rw).max(0.0);
        } else {
            let rh = h * frac;
            out.push(TreemapRect {
                label: label.clone(),
                path: path.clone(),
                size_bytes: *size,
                rect: [x, y, w, rh],
            });
            y += rh;
            h = (h - rh).max(0.0);
        }
        remaining = (remaining - *size as f32).max(1.0);
    }
    out
}

/// Moves confirmed storage cleanup paths to Trash (never permanent `rm -rf`).
/// Refuses filesystem root `/` and the user's home directory itself.
pub fn trash_cleanup_paths(paths: &[PathBuf], confirmed: bool) -> Result<usize> {
    if !confirmed {
        return Err(DevPanelError::ConsentRequired(
            "Explicit confirmation required before moving files to Trash.".into(),
        ));
    }
    let home = directories::BaseDirs::new().map(|b| b.home_dir().to_owned());
    let protected_roots: &[&str] = &[
        "/System",
        "/Library",
        "/Applications",
        "/Users",
        "/bin",
        "/sbin",
        "/usr",
        "/etc",
        "/var",
        "/private",
    ];
    for p in paths {
        let canon = p.canonicalize().unwrap_or_else(|_| p.clone());
        if canon.parent().is_none() {
            return Err(DevPanelError::Security(
                "Refusing to move filesystem root to Trash.".into(),
            ));
        }
        if protected_roots.iter().any(|r| canon == Path::new(r)) {
            return Err(DevPanelError::Security(format!(
                "Refusing to move protected system path '{}' to Trash.",
                canon.display()
            )));
        }
        if let Some(ref h) = home {
            let canon_home = h.canonicalize().unwrap_or_else(|_| h.clone());
            let protected_home = [
                canon_home.clone(),
                canon_home.join("Library"),
                canon_home.join("Documents"),
                canon_home.join("Desktop"),
                canon_home.join("Downloads"),
                canon_home.join("Developer"),
                canon_home.join("Pictures"),
                canon_home.join("Music"),
                canon_home.join("Movies"),
            ];
            if protected_home.contains(&canon) {
                return Err(DevPanelError::Security(format!(
                    "Refusing to move protected user directory '{}' to Trash.",
                    canon.display()
                )));
            }
        }
    }
    let mut count = 0usize;
    for p in paths {
        move_to_trash(p)?;
        count += 1;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_finds_duplicates_empty_dirs_and_dev_caches() {
        let tmp = tempfile::tempdir().unwrap();
        let nm = tmp.path().join("node_modules");
        let empty = tmp.path().join("empty_folder");
        fs::create_dir_all(&nm).unwrap();
        fs::create_dir_all(&empty).unwrap();
        let payload = vec![42u8; 8192];
        fs::write(nm.join("a.bin"), &payload).unwrap();
        fs::write(tmp.path().join("b.bin"), &payload).unwrap();

        let cancel = Arc::new(AtomicBool::new(false));
        let rep = scan_storage(tmp.path(), 5, &cancel);
        assert!(!rep.cancelled);
        assert_eq!(rep.duplicates.len(), 1);
        assert!(rep.empty_dirs.contains(&empty));
        assert!(rep.dev_caches.iter().any(|c| c.category == "node_modules"));
        assert!(!rep.treemap.is_empty());
        assert!(trash_cleanup_paths(&[PathBuf::from("/")], true).is_err());
        assert!(trash_cleanup_paths(&[PathBuf::from("/System")], true).is_err());
        if let Some(base) = directories::BaseDirs::new() {
            assert!(trash_cleanup_paths(&[base.home_dir().join("Documents")], true).is_err());
            assert!(trash_cleanup_paths(&[base.home_dir().join("Developer")], true).is_err());
        }

        // Non-empty directory deeper than max_depth must NOT be reported as empty.
        let deep_parent = tmp.path().join("d1");
        let deep_child = deep_parent.join("d2/d3");
        fs::create_dir_all(&deep_child).unwrap();
        fs::write(deep_child.join("keep.txt"), b"x").unwrap();
        let shallow = scan_storage(tmp.path(), 1, &cancel);
        assert!(!shallow.empty_dirs.contains(&deep_parent));
        assert!(!shallow.empty_dirs.contains(&deep_parent.join("d2")));
    }
}
