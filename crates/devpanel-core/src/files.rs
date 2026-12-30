//! Developer-friendly File Explorer service (`filesystem_service`).
//!
//! Provides directory listing, sorting, filtering, safe file operations (copy, move,
//! duplicate, rename, create, Trash), path formatting, metadata/permission/MIME inspection,
//! symlink awareness, cancellable folder-size calculation, and multi-tab / dual-pane state.

use crate::error::{DevPanelError, Result};
use crate::macos_native::move_to_trash;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use walkdir::WalkDir;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortField {
    Name,
    Size,
    Type,
    Modified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewMode {
    List,
    Grid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathCopyFormat {
    AbsoluteFile,
    AbsoluteDirectory,
    FileName,
    ParentDirectory,
    RelativeToProject,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirEntryInfo {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub symlink_target: Option<PathBuf>,
    pub is_hidden: bool,
    pub size_bytes: u64,
    pub extension: String,
    pub mime_type: String,
    pub modified: Option<DateTime<Utc>>,
    pub created: Option<DateTime<Utc>>,
    pub mode_octal: String,
    pub mode_rwx: String,
    pub readonly: bool,
}

#[derive(Debug, Clone)]
pub struct ListDirOptions {
    pub show_hidden: bool,
    pub sort_by: SortField,
    pub ascending: bool,
    pub search: String,
    pub ext_filter: Option<String>,
}

impl Default for ListDirOptions {
    fn default() -> Self {
        Self {
            show_hidden: false,
            sort_by: SortField::Name,
            ascending: true,
            search: String::new(),
            ext_filter: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileClipboardOp {
    Copy,
    Cut,
}

#[derive(Debug, Clone)]
pub struct FileClipboard {
    pub op: FileClipboardOp,
    pub paths: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct ExplorerTab {
    pub id: String,
    pub current_dir: PathBuf,
    pub back_stack: Vec<PathBuf>,
    pub forward_stack: Vec<PathBuf>,
    pub selected: BTreeSet<PathBuf>,
    pub view_mode: ViewMode,
}

impl ExplorerTab {
    pub fn new(id: impl Into<String>, dir: PathBuf) -> Self {
        Self {
            id: id.into(),
            current_dir: dir,
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
            selected: BTreeSet::new(),
            view_mode: ViewMode::List,
        }
    }

    pub fn navigate(&mut self, dir: PathBuf) {
        if dir != self.current_dir {
            self.back_stack.push(self.current_dir.clone());
            if self.back_stack.len() > 64 {
                self.back_stack.remove(0);
            }
            self.forward_stack.clear();
            self.current_dir = dir;
            self.selected.clear();
        }
    }

    pub fn go_back(&mut self) -> bool {
        if let Some(prev) = self.back_stack.pop() {
            self.forward_stack.push(self.current_dir.clone());
            self.current_dir = prev;
            self.selected.clear();
            true
        } else {
            false
        }
    }

    pub fn go_forward(&mut self) -> bool {
        if let Some(next) = self.forward_stack.pop() {
            self.back_stack.push(self.current_dir.clone());
            self.current_dir = next;
            self.selected.clear();
            true
        } else {
            false
        }
    }

    pub fn go_parent(&mut self) -> bool {
        if let Some(parent) = self.current_dir.parent().map(Path::to_owned) {
            self.navigate(parent);
            true
        } else {
            false
        }
    }
}

/// Lists immediate entries of `dir` with symlink-aware metadata, filtering, and sorting.
pub fn list_dir(dir: &Path, opts: &ListDirOptions) -> Result<Vec<DirEntryInfo>> {
    if !dir.exists() {
        return Err(DevPanelError::NotFound(format!(
            "Directory does not exist: {}",
            dir.display()
        )));
    }
    let read = fs::read_dir(dir).map_err(|source| DevPanelError::IoPath {
        path: dir.to_owned(),
        source,
    })?;

    let needle = opts.search.trim().to_lowercase();
    let ext_filter = opts
        .ext_filter
        .as_deref()
        .map(|s| s.trim().trim_start_matches('.').to_lowercase())
        .filter(|s| !s.is_empty());

    let mut out = Vec::new();
    for entry_res in read {
        let Ok(entry) = entry_res else {
            continue;
        };
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_hidden = name.starts_with('.');
        if !opts.show_hidden && is_hidden {
            continue;
        }
        if !needle.is_empty() && !name.to_lowercase().contains(&needle) {
            continue;
        }
        if let Ok(info) = inspect_entry(&path) {
            if let Some(ref ef) = ext_filter
                && (info.is_dir || info.extension.to_lowercase() != *ef)
            {
                continue;
            }
            out.push(info);
        }
    }

    out.sort_by(|a, b| {
        // Directories always group before files for familiar Explorer navigation.
        let dir_ord = b.is_dir.cmp(&a.is_dir);
        if dir_ord != std::cmp::Ordering::Equal {
            return dir_ord;
        }
        let ord = match opts.sort_by {
            SortField::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            SortField::Size => a.size_bytes.cmp(&b.size_bytes),
            SortField::Type => a
                .extension
                .to_lowercase()
                .cmp(&b.extension.to_lowercase())
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            SortField::Modified => a.modified.cmp(&b.modified),
        };
        if opts.ascending { ord } else { ord.reverse() }
    });
    Ok(out)
}

/// Reads detailed metadata, Unix permissions, symlink target, and MIME guess for `path`.
pub fn inspect_entry(path: &Path) -> Result<DirEntryInfo> {
    let lmeta = fs::symlink_metadata(path).map_err(|source| DevPanelError::IoPath {
        path: path.to_owned(),
        source,
    })?;
    let is_symlink = lmeta.file_type().is_symlink();
    let symlink_target = if is_symlink {
        fs::read_link(path).ok()
    } else {
        None
    };
    let meta = fs::metadata(path).unwrap_or(lmeta.clone());
    let is_dir = meta.is_dir();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    let extension = if is_dir {
        String::new()
    } else {
        path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_string()
    };
    let mime_type = guess_mime_type(path, is_dir).to_string();
    let modified = meta.modified().ok().map(DateTime::<Utc>::from);
    let created = meta.created().ok().map(DateTime::<Utc>::from);
    let (mode_octal, mode_rwx) = format_unix_mode(&lmeta);

    Ok(DirEntryInfo {
        is_hidden: name.starts_with('.'),
        name,
        path: path.to_owned(),
        is_dir,
        is_symlink,
        symlink_target,
        size_bytes: if is_dir { 0 } else { meta.len() },
        extension,
        mime_type,
        modified,
        created,
        mode_octal,
        mode_rwx,
        readonly: meta.permissions().readonly(),
    })
}

fn format_unix_mode(meta: &fs::Metadata) -> (String, String) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode();
        let perm = mode & 0o777;
        let kind = if meta.file_type().is_symlink() {
            'l'
        } else if meta.is_dir() {
            'd'
        } else {
            '-'
        };
        let mut s = String::with_capacity(10);
        s.push(kind);
        for shift in [6, 3, 0] {
            let bits = (perm >> shift) & 0o7;
            s.push(if bits & 4 != 0 { 'r' } else { '-' });
            s.push(if bits & 2 != 0 { 'w' } else { '-' });
            s.push(if bits & 1 != 0 { 'x' } else { '-' });
        }
        (format!("{perm:04o}"), s)
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        ("----".into(), "----------".into())
    }
}

pub fn guess_mime_type(path: &Path, is_dir: bool) -> &'static str {
    if is_dir {
        return "inode/directory";
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .as_deref()
    {
        Some("rs") => "text/x-rust",
        Some("java") => "text/x-java-source",
        Some("kt") | Some("kts") => "text/x-kotlin",
        Some("js") | Some("mjs") | Some("cjs") => "application/javascript",
        Some("ts") | Some("tsx") => "text/typescript",
        Some("jsx") => "text/jsx",
        Some("php") => "text/x-php",
        Some("py") => "text/x-python",
        Some("go") => "text/x-go",
        Some("json") => "application/json",
        Some("toml") => "application/toml",
        Some("yaml") | Some("yml") => "application/yaml",
        Some("xml") | Some("plist") => "application/xml",
        Some("html") | Some("htm") => "text/html",
        Some("css") => "text/css",
        Some("md") | Some("markdown") => "text/markdown",
        Some("txt") | Some("log") | Some("env") => "text/plain",
        Some("sh") | Some("zsh") | Some("bash") => "application/x-sh",
        Some("sql") => "application/sql",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        Some("pdf") => "application/pdf",
        Some("zip") => "application/zip",
        Some("gz") | Some("tgz") => "application/gzip",
        Some("tar") => "application/x-tar",
        Some("7z") => "application/x-7z-compressed",
        Some("mp4") => "video/mp4",
        Some("mp3") => "audio/mpeg",
        Some("wasm") => "application/wasm",
        Some("pem") | Some("crt") | Some("cer") => "application/x-x509-ca-cert",
        _ => "application/octet-stream",
    }
}

/// Formats `path` according to Developer Explorer copy-path actions.
pub fn format_path(path: &Path, fmt: PathCopyFormat, project_root: Option<&Path>) -> String {
    match fmt {
        PathCopyFormat::AbsoluteFile => path.to_string_lossy().into_owned(),
        PathCopyFormat::AbsoluteDirectory => {
            if path.is_dir() {
                path.to_string_lossy().into_owned()
            } else {
                path.parent()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned())
            }
        }
        PathCopyFormat::FileName => path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned()),
        PathCopyFormat::ParentDirectory => path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| "/".into()),
        PathCopyFormat::RelativeToProject => {
            if let Some(root) = project_root
                && let Ok(rel) = path.strip_prefix(root)
            {
                return rel.to_string_lossy().into_owned();
            }
            path.to_string_lossy().into_owned()
        }
    }
}

/// Breadcrumb segments for `path`, e.g. `[("/", "/"), ("Users", "/Users"), ...]`.
pub fn breadcrumbs(path: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut accum = PathBuf::new();
    for comp in path.components() {
        accum.push(comp.as_os_str());
        let label = match comp {
            std::path::Component::RootDir => "/".to_string(),
            other => other.as_os_str().to_string_lossy().into_owned(),
        };
        out.push((label, accum.clone()));
    }
    out
}

pub fn create_file(dir: &Path, name: &str) -> Result<PathBuf> {
    let clean = validate_entry_name(name)?;
    let target = dir.join(clean);
    if fs::symlink_metadata(&target).is_ok() {
        return Err(DevPanelError::AlreadyExists(target.display().to_string()));
    }
    fs::write(&target, b"").map_err(|source| DevPanelError::IoPath {
        path: target.clone(),
        source,
    })?;
    Ok(target)
}

pub fn create_dir(dir: &Path, name: &str) -> Result<PathBuf> {
    let clean = validate_entry_name(name)?;
    let target = dir.join(clean);
    if fs::symlink_metadata(&target).is_ok() {
        return Err(DevPanelError::AlreadyExists(target.display().to_string()));
    }
    fs::create_dir(&target).map_err(|source| DevPanelError::IoPath {
        path: target.clone(),
        source,
    })?;
    Ok(target)
}

pub fn rename_item(path: &Path, new_name: &str) -> Result<PathBuf> {
    let clean = validate_entry_name(new_name)?;
    let parent = path
        .parent()
        .ok_or_else(|| DevPanelError::Validation("Cannot rename root directory".into()))?;
    let target = parent.join(clean);
    if target == path {
        return Ok(target);
    }
    let case_only_same_file = path
        .file_name()
        .and_then(|n| n.to_str())
        .zip(target.file_name().and_then(|n| n.to_str()))
        .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
    if !case_only_same_file && fs::symlink_metadata(&target).is_ok() {
        return Err(DevPanelError::AlreadyExists(target.display().to_string()));
    }
    fs::rename(path, &target).map_err(|source| DevPanelError::IoPath {
        path: path.to_owned(),
        source,
    })?;
    Ok(target)
}

pub fn duplicate_item(path: &Path) -> Result<PathBuf> {
    let parent = path
        .parent()
        .ok_or_else(|| DevPanelError::Validation("Cannot duplicate root directory".into()))?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("copy");
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let mut idx = 1usize;
    let dest = loop {
        let candidate_name = if ext.is_empty() {
            if idx == 1 {
                format!("{stem} copy")
            } else {
                format!("{stem} copy {idx}")
            }
        } else if idx == 1 {
            format!("{stem} copy.{ext}")
        } else {
            format!("{stem} copy {idx}.{ext}")
        };
        let cand = parent.join(candidate_name);
        if !cand.exists() {
            break cand;
        }
        idx += 1;
    };
    copy_path_recursive(path, &dest)?;
    Ok(dest)
}

pub fn copy_items_to_dir(sources: &[PathBuf], dest_dir: &Path) -> Result<Vec<PathBuf>> {
    let mut created = Vec::new();
    for src in sources {
        let name = src
            .file_name()
            .ok_or_else(|| DevPanelError::Validation("Source has no file name".into()))?;
        let mut target = dest_dir.join(name);
        if target == *src {
            created.push(duplicate_item(src)?);
            continue;
        }
        if target.exists() {
            // Avoid silent overwrite: append suffix.
            let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("copy");
            let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("");
            let mut n = 1;
            target = loop {
                let cname = if ext.is_empty() {
                    format!("{stem} ({n})")
                } else {
                    format!("{stem} ({n}).{ext}")
                };
                let c = dest_dir.join(cname);
                if !c.exists() {
                    break c;
                }
                n += 1;
            };
        }
        // Prevent copying a directory into its own descendant (canonicalized against symlinks).
        let canon_src = src.canonicalize().unwrap_or_else(|_| src.clone());
        let canon_dest = dest_dir
            .canonicalize()
            .unwrap_or_else(|_| dest_dir.to_owned());
        if canon_src.is_dir() && canon_dest.starts_with(&canon_src) {
            return Err(DevPanelError::Validation(
                "Cannot copy a folder into itself".into(),
            ));
        }
        copy_path_recursive(src, &target)?;
        created.push(target);
    }
    Ok(created)
}

pub fn move_items_to_dir(sources: &[PathBuf], dest_dir: &Path) -> Result<Vec<PathBuf>> {
    let mut moved = Vec::new();
    let canon_dest = dest_dir
        .canonicalize()
        .unwrap_or_else(|_| dest_dir.to_owned());
    for src in sources {
        let name = src
            .file_name()
            .ok_or_else(|| DevPanelError::Validation("Source has no file name".into()))?;
        let canon_src = src.canonicalize().unwrap_or_else(|_| src.clone());
        if canon_src.is_dir() && canon_dest.starts_with(&canon_src) {
            return Err(DevPanelError::Validation(
                "Cannot move a folder into itself".into(),
            ));
        }
        let target = dest_dir.join(name);
        if target == *src {
            continue;
        }
        if target.exists() {
            return Err(DevPanelError::AlreadyExists(target.display().to_string()));
        }
        match fs::rename(src, &target) {
            Ok(()) => moved.push(target),
            Err(_) => {
                // Cross-volume fallback: copy then trash original only if copy succeeds.
                copy_path_recursive(src, &target)?;
                move_to_trash(src)?;
                moved.push(target);
            }
        }
    }
    Ok(moved)
}

pub fn trash_items(paths: &[PathBuf]) -> Result<usize> {
    let mut count = 0usize;
    for p in paths {
        move_to_trash(p)?;
        count += 1;
    }
    Ok(count)
}

fn copy_path_recursive(src: &Path, dst: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(src).map_err(|source| DevPanelError::IoPath {
        path: src.to_owned(),
        source,
    })?;
    if meta.file_type().is_symlink() {
        #[cfg(unix)]
        {
            let target = fs::read_link(src)?;
            std::os::unix::fs::symlink(target, dst)?;
            return Ok(());
        }
    }
    if meta.is_dir() {
        fs::create_dir_all(dst).map_err(|source| DevPanelError::IoPath {
            path: dst.to_owned(),
            source,
        })?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_path_recursive(&entry.path(), &dst.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        fs::copy(src, dst).map_err(|source| DevPanelError::IoPath {
            path: dst.to_owned(),
            source,
        })?;
        Ok(())
    }
}

/// Calculates directory size incrementally without following symlinks.
pub fn calculate_dir_size(dir: &Path, cancel: &Arc<AtomicBool>) -> Result<(u64, usize)> {
    let mut total = 0u64;
    let mut files = 0usize;
    for entry in WalkDir::new(dir).follow_links(false).into_iter().flatten() {
        if cancel.load(Ordering::Relaxed) {
            return Err(DevPanelError::Cancelled);
        }
        if entry.file_type().is_file()
            && let Ok(meta) = entry.metadata()
        {
            total = total.saturating_add(meta.len());
            files += 1;
        }
    }
    Ok((total, files))
}

/// Searches recursively inside `root` (bounded depth/results) without following symlinks.
pub fn search_files(
    root: &Path,
    query: &str,
    max_results: usize,
    show_hidden: bool,
    cancel: &Arc<AtomicBool>,
) -> Vec<DirEntryInfo> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for entry in WalkDir::new(root)
        .max_depth(6)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            show_hidden || e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.')
        })
        .flatten()
    {
        if cancel.load(Ordering::Relaxed) || out.len() >= max_results {
            break;
        }
        if entry.depth() == 0 {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if name.to_lowercase().contains(&q)
            && let Ok(info) = inspect_entry(entry.path())
        {
            out.push(info);
        }
    }
    out
}

pub fn validate_entry_name(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
    {
        return Err(DevPanelError::Validation(format!(
            "Invalid file or folder name: '{name}'"
        )));
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_crud_unicode_spaces_and_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = create_dir(tmp.path(), "My Café Folder").unwrap();
        let f = create_file(&dir, "hello world.rs").unwrap();
        assert!(f.exists());

        let renamed = rename_item(&f, "greet world.rs").unwrap();
        assert!(renamed.exists());
        let dup = duplicate_item(&renamed).unwrap();
        assert!(dup.exists());

        assert_eq!(
            format_path(
                &renamed,
                PathCopyFormat::RelativeToProject,
                Some(tmp.path())
            ),
            "My Café Folder/greet world.rs"
        );
        assert_eq!(
            format_path(&renamed, PathCopyFormat::FileName, None),
            "greet world.rs"
        );

        let entries = list_dir(&dir, &ListDirOptions::default()).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].mime_type, "text/x-rust");

        assert!(rename_item(&renamed, "../escape").is_err());
        assert!(validate_entry_name("a/b").is_err());

        // Case-only rename must succeed (APFS/case-insensitive safe).
        let case_renamed = rename_item(&renamed, "Greet World.rs").unwrap();
        assert_eq!(
            case_renamed.file_name().and_then(|n| n.to_str()),
            Some("Greet World.rs")
        );

        #[cfg(unix)]
        {
            let dangling = dir.join("dangling.txt");
            std::os::unix::fs::symlink(tmp.path().join("missing-target.txt"), &dangling).unwrap();
            assert!(create_file(&dir, "dangling.txt").is_err());
        }
    }

    #[test]
    fn explorer_tab_navigation_history() {
        let mut tab = ExplorerTab::new("t1", PathBuf::from("/tmp"));
        tab.navigate(PathBuf::from("/var"));
        tab.navigate(PathBuf::from("/usr"));
        assert!(tab.go_back());
        assert_eq!(tab.current_dir, PathBuf::from("/var"));
        assert!(tab.go_forward());
        assert_eq!(tab.current_dir, PathBuf::from("/usr"));
    }
}
