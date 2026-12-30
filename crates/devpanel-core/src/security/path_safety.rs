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

    // Lexical normalization first so `..` above root is rejected early.
    let joined_lex = normalize_safe_path(&joined)?;

    // Canonicalize the deepest existing ancestor (using symlink_metadata so dangling symlinks
    // and non-existent targets under symlinked parents cannot bypass the root boundary).
    let target = if std::fs::symlink_metadata(&joined_lex).is_ok() {
        joined_lex
            .canonicalize()
            .map_err(|source| DevPanelError::IoPath {
                path: joined_lex.clone(),
                source,
            })?
    } else {
        let mut ancestor = joined_lex.as_path();
        let mut tail = Vec::new();
        while std::fs::symlink_metadata(ancestor).is_err() {
            if let Some(name) = ancestor.file_name() {
                tail.push(name.to_owned());
            }
            match ancestor.parent() {
                Some(parent) => ancestor = parent,
                None => break,
            }
        }
        let mut resolved = ancestor
            .canonicalize()
            .map_err(|source| DevPanelError::IoPath {
                path: ancestor.to_owned(),
                source,
            })?;
        for seg in tail.into_iter().rev() {
            resolved.push(seg);
        }
        normalize_safe_path(&resolved)?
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_dangling_symlink_and_symlinked_parent_escape() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        #[cfg(unix)]
        {
            let dangling = root.join("dangling.txt");
            std::os::unix::fs::symlink(outside.join("future.txt"), &dangling).unwrap();
            assert!(resolve_within_root(&root, &dangling).is_err());

            let parent_link = root.join("sub");
            std::os::unix::fs::symlink(&outside, &parent_link).unwrap();
            assert!(resolve_within_root(&root, &parent_link.join("nested/file.txt")).is_err());
        }

        let safe = root.join("nested/ok.txt");
        assert!(resolve_within_root(&root, &safe).is_ok());
    }
}
