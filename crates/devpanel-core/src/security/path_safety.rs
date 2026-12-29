use crate::error::{DevPanelError, Result};
use std::path::{Component, Path, PathBuf};

/// Resolves `candidate` relative to `root` and guarantees the resolved canonical path
/// remains inside `root` (defending against `..` traversal, null bytes, and symlink escapes).
pub fn resolve_within_root(root: &Path, candidate: &Path) -> Result<PathBuf> {
    let raw = candidate.to_string_lossy();
    if raw.contains('\0') || root.to_string_lossy().contains('\0') {
        return Err(DevPanelError::Security("Path contains null byte".into()));
    }

    let canon_root = root
        .canonicalize()
        .map_err(|source| DevPanelError::IoPath {
            path: root.to_owned(),
            source,
        })?;

    let joined = if candidate.is_absolute() {
        candidate.to_owned()
    } else {
        canon_root.join(candidate)
    };

    // Lexical check first if target doesn't exist yet.
    let target = if joined.exists() {
        joined
            .canonicalize()
            .map_err(|source| DevPanelError::IoPath {
                path: joined.clone(),
                source,
            })?
    } else {
        normalize_safe_path(&joined)?
    };

    if !target.starts_with(&canon_root) {
        return Err(DevPanelError::Security(format!(
            "Path traversal blocked: '{}' escapes root '{}'",
            candidate.display(),
            root.display()
        )));
    }
    Ok(target)
}

/// Normalizes lexical `.` and `..` components without touching the filesystem, rejecting
/// null bytes or attempts to climb above the filesystem root.
pub fn normalize_safe_path(path: &Path) -> Result<PathBuf> {
    if path.to_string_lossy().contains('\0') {
        return Err(DevPanelError::Security("Path contains null byte".into()));
    }
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return Err(DevPanelError::Security(format!(
                        "Path '{}' attempts to traverse above root",
                        path.display()
                    )));
                }
            }
            Component::Normal(c) => out.push(c),
        }
    }
    Ok(out)
}
