//! Centralized macOS Application Manager & safe Trash-first uninstaller (`application_service`).
//!
//! Never auto-removes shared libraries, user documents, or ambiguous short names.
//! Always previews exact paths and sizes and moves user-selected items to Trash.

use crate::error::{DevPanelError, Result};
use crate::macos_native::move_to_trash;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledApp {
    pub name: String,
    pub path: PathBuf,
    pub bundle_id: Option<String>,
    pub version: Option<String>,
    pub category: Option<String>,
    pub associated_extensions: Vec<String>,
    pub size_bytes: Option<u64>,
    pub is_system_app: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftoverConfidence {
    ExactBundleId,
    ExactAppName,
}

impl LeftoverConfidence {
    pub fn label(&self) -> &'static str {
        match self {
            LeftoverConfidence::ExactBundleId => "Exact Bundle ID",
            LeftoverConfidence::ExactAppName => "Exact App Name",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppLeftover {
    pub path: PathBuf,
    pub category: String,
    pub confidence: LeftoverConfidence,
    pub size_bytes: u64,
    pub selected: bool,
}

/// Discovers installed `.app` bundles across `/Applications`, `/System/Applications`,
/// `/System/Applications/Utilities`, and `~/Applications`.
pub fn discover_installed_apps() -> Vec<InstalledApp> {
    let mut roots = vec![
        (PathBuf::from("/Applications"), false),
        (PathBuf::from("/System/Applications"), true),
        (PathBuf::from("/System/Applications/Utilities"), true),
    ];
    if let Some(base) = directories::BaseDirs::new() {
        roots.push((base.home_dir().join("Applications"), false));
    }

    let mut apps = Vec::new();
    for (root, is_system) in roots {
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("app")
                && let Some(app) = parse_app_bundle(&path, is_system)
            {
                apps.push(app);
            }
        }
    }

    apps.sort_by_key(|a| a.name.to_lowercase());
    apps.dedup_by(|a, b| a.path == b.path);
    apps
}

fn parse_app_bundle(path: &Path, is_system_app: bool) -> Option<InstalledApp> {
    let fallback_name = path.file_stem()?.to_string_lossy().into_owned();
    let plist_path = path.join("Contents/Info.plist");
    let mut name = fallback_name;
    let mut bundle_id = None;
    let mut version = None;
    let mut category = None;
    let mut exts = Vec::new();

    if let Ok(val) = plist::Value::from_file(plist_path)
        && let Some(dict) = val.as_dictionary()
    {
        if let Some(n) = dict
            .get("CFBundleDisplayName")
            .or_else(|| dict.get("CFBundleName"))
            .and_then(|v| v.as_string())
            && !n.trim().is_empty()
        {
            name = n.trim().to_string();
        }
        bundle_id = dict
            .get("CFBundleIdentifier")
            .and_then(|v| v.as_string())
            .map(str::to_string);
        version = dict
            .get("CFBundleShortVersionString")
            .or_else(|| dict.get("CFBundleVersion"))
            .and_then(|v| v.as_string())
            .map(str::to_string);
        category = dict
            .get("LSApplicationCategoryType")
            .and_then(|v| v.as_string())
            .map(|s| s.replace("public.app-category.", "").replace('-', " "));
        if let Some(doc_types) = dict.get("CFBundleDocumentTypes").and_then(|v| v.as_array()) {
            for dt in doc_types {
                if let Some(d) = dt.as_dictionary()
                    && let Some(arr) = d.get("CFBundleTypeExtensions").and_then(|v| v.as_array())
                {
                    for ext in arr {
                        if let Some(s) = ext.as_string()
                            && !s.is_empty()
                            && s != "*"
                            && !exts.contains(&s.to_lowercase())
                        {
                            exts.push(s.to_lowercase());
                        }
                    }
                }
            }
        }
    }
    exts.sort();
    exts.truncate(24);

    Some(InstalledApp {
        name,
        path: path.to_owned(),
        bundle_id,
        version,
        category,
        associated_extensions: exts,
        size_bytes: None,
        is_system_app,
    })
}

/// Computes an app bundle's disk usage lazily (never runs for every app at startup).
pub fn calculate_app_size(path: &Path) -> u64 {
    let mut total = 0u64;
    for entry in WalkDir::new(path).follow_links(false).into_iter().flatten() {
        if entry.file_type().is_file()
            && let Ok(meta) = entry.metadata()
        {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

/// Finds high-confidence user-scoped leftover candidates in `~/Library/*` for preview.
///
/// SAFETY GUARANTEES:
/// - Never scans `~/Documents`, `~/Desktop`, `/System`, `/usr`, or shared Frameworks.
/// - Only matches exact bundle IDs (preferred) or exact app names with length >= 4 chars.
/// - Never deletes anything automatically; caller must display paths and confirm.
pub fn find_app_leftovers(app: &InstalledApp) -> Vec<AppLeftover> {
    let Some(base) = directories::BaseDirs::new() else {
        return Vec::new();
    };
    find_app_leftovers_in_home(app, base.home_dir())
}

pub fn find_app_leftovers_in_home(app: &InstalledApp, home: &Path) -> Vec<AppLeftover> {
    let lib = home.join("Library");
    let dirs = [
        ("Application Support", lib.join("Application Support")),
        ("Preferences", lib.join("Preferences")),
        ("Caches", lib.join("Caches")),
        ("Logs", lib.join("Logs")),
        ("Saved State", lib.join("Saved Application State")),
        ("HTTP Storages", lib.join("HTTPStorages")),
        ("WebKit", lib.join("WebKit")),
        ("Containers", lib.join("Containers")),
    ];

    let bid_lower = app
        .bundle_id
        .as_deref()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| s.len() >= 6 && s.contains('.'));
    let name_lower = {
        let n = app.name.trim().to_lowercase();
        (n.len() >= 4
            && !matches!(
                n.as_str(),
                "app" | "code" | "mail" | "note" | "data" | "test"
            ))
        .then_some(n)
    };

    let mut out = Vec::new();
    for (cat, dir) in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().to_lowercase();
            let stem = fname
                .trim_end_matches(".plist")
                .trim_end_matches(".savedstate")
                .trim_end_matches(".binarycookies");

            let confidence = if let Some(ref bid) = bid_lower
                && (stem == bid.as_str() || fname.starts_with(&format!("{bid}.")))
            {
                Some(LeftoverConfidence::ExactBundleId)
            } else if let Some(ref nm) = name_lower
                && stem == nm.as_str()
            {
                Some(LeftoverConfidence::ExactAppName)
            } else {
                None
            };

            if let Some(conf) = confidence {
                let path = entry.path();
                let size_bytes = if path.is_dir() {
                    calculate_app_size(&path)
                } else {
                    fs::metadata(&path).map(|m| m.len()).unwrap_or(0)
                };
                out.push(AppLeftover {
                    path,
                    category: cat.to_string(),
                    confidence: conf,
                    size_bytes,
                    selected: conf == LeftoverConfidence::ExactBundleId,
                });
            }
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));
    out
}

/// Safely moves the `.app` bundle (if non-system and confirmed) and selected user leftover paths
/// to Trash. Never uses permanent deletion.
pub fn uninstall_to_trash(
    app: &InstalledApp,
    selected_leftovers: &[PathBuf],
    include_app_bundle: bool,
    confirmed: bool,
) -> Result<usize> {
    let home = directories::BaseDirs::new()
        .map(|b| b.home_dir().to_owned())
        .ok_or_else(|| DevPanelError::Io(std::io::Error::other("Home directory unavailable")))?;
    uninstall_to_trash_in_home(
        app,
        selected_leftovers,
        include_app_bundle,
        confirmed,
        &home,
    )
}

/// Defense-in-depth variant verifying every leftover path resides strictly under `home/Library/`.
pub fn uninstall_to_trash_in_home(
    app: &InstalledApp,
    selected_leftovers: &[PathBuf],
    include_app_bundle: bool,
    confirmed: bool,
    home: &Path,
) -> Result<usize> {
    if !confirmed {
        return Err(DevPanelError::ConsentRequired(
            "Explicit confirmation is required before moving an application to Trash.".into(),
        ));
    }
    if include_app_bundle {
        let is_bundle = app.path.extension().and_then(|e| e.to_str()) == Some("app");
        let under_system = app.path.starts_with("/System");
        if app.is_system_app || !is_bundle || under_system {
            return Err(DevPanelError::Security(
                "Refusing to remove a built-in macOS system application or non-.app path.".into(),
            ));
        }
    }
    let lib_root = home.join("Library");
    let canon_lib = lib_root
        .canonicalize()
        .map_err(|source| DevPanelError::IoPath {
            path: lib_root.clone(),
            source,
        })?;
    // Validate all leftover paths strictly before trashing anything (must be >= 2 levels under ~/Library).
    let mut safe_leftovers = Vec::with_capacity(selected_leftovers.len());
    for path in selected_leftovers {
        let safe = crate::security::path_safety::resolve_within_root(&lib_root, path)?;
        let depth = safe
            .strip_prefix(&canon_lib)
            .map(|rel| rel.components().count())
            .unwrap_or(0);
        if depth < 2 {
            return Err(DevPanelError::Security(format!(
                "Refusing to trash top-level Library directory: '{}'",
                safe.display()
            )));
        }
        safe_leftovers.push(safe);
    }
    let mut moved = 0usize;
    if include_app_bundle {
        move_to_trash(&app.path)?;
        moved += 1;
    }
    for path in safe_leftovers {
        move_to_trash(&path)?;
        moved += 1;
    }
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leftover_scanner_matches_exact_bundle_id_and_skips_ambiguous_names() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let prefs = home.join("Library/Preferences");
        let support = home.join("Library/Application Support");
        let docs = home.join("Documents");
        fs::create_dir_all(&prefs).unwrap();
        fs::create_dir_all(&support).unwrap();
        fs::create_dir_all(&docs).unwrap();

        fs::write(prefs.join("com.example.demo.plist"), b"abc").unwrap();
        fs::create_dir_all(support.join("DemoApp")).unwrap();
        fs::write(support.join("OtherApp.txt"), b"keep").unwrap();
        fs::write(docs.join("com.example.demo.txt"), b"userdoc").unwrap();

        let app = InstalledApp {
            name: "DemoApp".into(),
            path: home.join("DemoApp.app"),
            bundle_id: Some("com.example.demo".into()),
            version: Some("1.0".into()),
            category: None,
            associated_extensions: vec![],
            size_bytes: None,
            is_system_app: false,
        };
        let found = find_app_leftovers_in_home(&app, home);
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|l| !l.path.starts_with(&docs)));

        // Defense-in-depth: refuse leftover path outside ~/Library/.
        let err = uninstall_to_trash_in_home(
            &app,
            &[docs.join("com.example.demo.txt")],
            false,
            true,
            home,
        );
        assert!(err.is_err());

        // Refuse depth < 2 under ~/Library/ (e.g., ~/Library/Preferences itself).
        assert!(uninstall_to_trash_in_home(&app, &[prefs], false, true, home).is_err());
        // Refuse app bundle without .app extension.
        let mut bad_app = app.clone();
        bad_app.path = home.join("NotABundle");
        assert!(uninstall_to_trash_in_home(&bad_app, &[], true, false, home).is_err());
    }
}
