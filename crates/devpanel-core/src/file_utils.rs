//! Independent File Utilities (`file_utility_service`).
//!
//! Includes text diff, binary compare, directory compare, streaming hashes
//! (SHA-256, SHA-512, legacy MD5), collision-safe batch rename with preview,
//! ZIP / TAR / TAR.GZ creation & extraction with strict Zip-Slip traversal defense,
//! dry-run folder synchronization, and optional `7z` detection.

use crate::error::{DevPanelError, Result};
use crate::files::validate_entry_name;
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use md5::Md5;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha512};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffKind {
    Equal,
    Added,
    Removed,
}

#[derive(Debug, Clone)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub left_no: Option<usize>,
    pub right_no: Option<usize>,
    pub text: String,
}

/// Computes a bounded line-by-line diff (LCS) between two UTF-8 text files.
pub fn diff_text_files(left: &Path, right: &Path) -> Result<Vec<DiffLine>> {
    let a = read_text_bounded(left, 512 * 1024)?;
    let b = read_text_bounded(right, 512 * 1024)?;
    let la: Vec<&str> = a.lines().collect();
    let lb: Vec<&str> = b.lines().collect();
    if la.len() * lb.len() > 2_000_000 {
        return Err(DevPanelError::Validation(
            "Files are too large for in-UI line diff (limit ~1,400 lines each).".into(),
        ));
    }
    Ok(diff_lines(&la, &lb))
}

fn diff_lines(a: &[&str], b: &[&str]) -> Vec<DiffLine> {
    let n = a.len();
    let m = b.len();
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push(DiffLine {
                kind: DiffKind::Equal,
                left_no: Some(i + 1),
                right_no: Some(j + 1),
                text: a[i].to_string(),
            });
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push(DiffLine {
                kind: DiffKind::Removed,
                left_no: Some(i + 1),
                right_no: None,
                text: a[i].to_string(),
            });
            i += 1;
        } else {
            out.push(DiffLine {
                kind: DiffKind::Added,
                left_no: None,
                right_no: Some(j + 1),
                text: b[j].to_string(),
            });
            j += 1;
        }
    }
    while i < n {
        out.push(DiffLine {
            kind: DiffKind::Removed,
            left_no: Some(i + 1),
            right_no: None,
            text: a[i].to_string(),
        });
        i += 1;
    }
    while j < m {
        out.push(DiffLine {
            kind: DiffKind::Added,
            left_no: None,
            right_no: Some(j + 1),
            text: b[j].to_string(),
        });
        j += 1;
    }
    out
}

fn read_text_bounded(path: &Path, max_bytes: u64) -> Result<String> {
    let meta = fs::metadata(path).map_err(|source| DevPanelError::IoPath {
        path: path.to_owned(),
        source,
    })?;
    if meta.len() > max_bytes {
        return Err(DevPanelError::Validation(format!(
            "File exceeds {} KB diff limit: {}",
            max_bytes / 1024,
            path.display()
        )));
    }
    fs::read_to_string(path).map_err(|source| DevPanelError::IoPath {
        path: path.to_owned(),
        source,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BinaryCompareResult {
    pub identical: bool,
    pub left_size: u64,
    pub right_size: u64,
    pub first_diff_offset: Option<u64>,
}

pub fn compare_binary_files(left: &Path, right: &Path) -> Result<BinaryCompareResult> {
    let mut fl = File::open(left)?;
    let mut fr = File::open(right)?;
    let ls = fl.metadata()?.len();
    let rs = fr.metadata()?.len();
    let mut bl = [0u8; 32 * 1024];
    let mut br = [0u8; 32 * 1024];
    let mut offset = 0u64;
    loop {
        let nl = fl.read(&mut bl)?;
        let nr = fr.read(&mut br)?;
        let min_n = nl.min(nr);
        for i in 0..min_n {
            if bl[i] != br[i] {
                return Ok(BinaryCompareResult {
                    identical: false,
                    left_size: ls,
                    right_size: rs,
                    first_diff_offset: Some(offset + i as u64),
                });
            }
        }
        if nl != nr {
            return Ok(BinaryCompareResult {
                identical: false,
                left_size: ls,
                right_size: rs,
                first_diff_offset: Some(offset + min_n as u64),
            });
        }
        if nl == 0 {
            break;
        }
        offset += nl as u64;
    }
    Ok(BinaryCompareResult {
        identical: true,
        left_size: ls,
        right_size: rs,
        first_diff_offset: None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirCompareStatus {
    OnlyLeft,
    OnlyRight,
    Modified,
}

#[derive(Debug, Clone)]
pub struct DirCompareItem {
    pub rel_path: PathBuf,
    pub status: DirCompareStatus,
}

pub fn compare_directories(left: &Path, right: &Path) -> Result<Vec<DirCompareItem>> {
    let ml = collect_rel_files(left)?;
    let mr = collect_rel_files(right)?;
    let keys: BTreeSet<PathBuf> = ml.keys().chain(mr.keys()).cloned().collect();
    let mut out = Vec::new();
    for k in keys {
        match (ml.get(&k), mr.get(&k)) {
            (Some(_), None) => out.push(DirCompareItem {
                rel_path: k,
                status: DirCompareStatus::OnlyLeft,
            }),
            (None, Some(_)) => out.push(DirCompareItem {
                rel_path: k,
                status: DirCompareStatus::OnlyRight,
            }),
            (Some(a), Some(b)) => {
                if a.0 != b.0
                    || hash_file_all(&left.join(&k))?.sha256
                        != hash_file_all(&right.join(&k))?.sha256
                {
                    out.push(DirCompareItem {
                        rel_path: k,
                        status: DirCompareStatus::Modified,
                    });
                }
            }
            (None, None) => {}
        }
    }
    Ok(out)
}

fn collect_rel_files(
    root: &Path,
) -> Result<BTreeMap<PathBuf, (u64, Option<std::time::SystemTime>)>> {
    let mut map = BTreeMap::new();
    for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
        if entry.file_type().is_file()
            && let Ok(rel) = entry.path().strip_prefix(root)
            && let Ok(meta) = entry.metadata()
        {
            map.insert(rel.to_owned(), (meta.len(), meta.modified().ok()));
        }
    }
    Ok(map)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileHashes {
    pub sha256: String,
    pub sha512: String,
    /// Provided solely for legacy verification compatibility.
    pub md5_legacy: String,
}

pub fn hash_file_all(path: &Path) -> Result<FileHashes> {
    let mut f = File::open(path).map_err(|source| DevPanelError::IoPath {
        path: path.to_owned(),
        source,
    })?;
    let mut s256 = Sha256::new();
    let mut s512 = Sha512::new();
    let mut md5 = Md5::new();
    let mut buf = [0u8; 32 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        s256.update(&buf[..n]);
        s512.update(&buf[..n]);
        md5.update(&buf[..n]);
    }
    Ok(FileHashes {
        sha256: hex::encode(s256.finalize()),
        sha512: hex::encode(s512.finalize()),
        md5_legacy: hex::encode(md5.finalize()),
    })
}

#[derive(Debug, Clone, Default)]
pub struct BatchRenameRule {
    pub prefix: String,
    pub suffix: String,
    pub find: String,
    pub replace: String,
    pub sequential: bool,
    pub start_index: usize,
    pub new_extension: String,
}

#[derive(Debug, Clone)]
pub struct RenamePreviewItem {
    pub original: PathBuf,
    pub target: PathBuf,
    pub new_name: String,
    pub collision: bool,
}

pub fn preview_batch_rename(files: &[PathBuf], rule: &BatchRenameRule) -> Vec<RenamePreviewItem> {
    let mut targets = BTreeSet::new();
    let mut out = Vec::new();
    for (idx, path) in files.iter().enumerate() {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let orig_ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_string();
        let mut new_stem = if !rule.find.is_empty() {
            stem.replace(&rule.find, &rule.replace)
        } else {
            stem
        };
        new_stem = format!("{}{new_stem}{}", rule.prefix, rule.suffix);
        if rule.sequential {
            new_stem = format!("{new_stem}_{:03}", rule.start_index + idx);
        }
        let ext = if !rule.new_extension.trim().is_empty() {
            rule.new_extension
                .trim()
                .trim_start_matches('.')
                .to_string()
        } else {
            orig_ext
        };
        let new_name = if ext.is_empty() {
            new_stem
        } else {
            format!("{new_stem}.{ext}")
        };
        let target = path.parent().unwrap_or(Path::new(".")).join(&new_name);
        let invalid = validate_entry_name(&new_name).is_err();
        let dup = !targets.insert(target.clone());
        let exists_other = target != *path && target.exists();
        out.push(RenamePreviewItem {
            original: path.clone(),
            target,
            new_name,
            collision: invalid || dup || exists_other,
        });
    }
    out
}

pub fn apply_batch_rename(preview: &[RenamePreviewItem], confirmed: bool) -> Result<usize> {
    if !confirmed {
        return Err(DevPanelError::ConsentRequired(
            "Confirm batch rename preview before applying.".into(),
        ));
    }
    if preview.iter().any(|p| p.collision) {
        return Err(DevPanelError::Validation(
            "Resolve filename collisions before applying batch rename.".into(),
        ));
    }
    let mut moved = 0usize;
    for item in preview {
        if item.original != item.target {
            fs::rename(&item.original, &item.target)?;
            moved += 1;
        }
    }
    Ok(moved)
}

/// Rejects absolute paths and `..` traversal components (Zip Slip defense).
fn safe_archive_rel_path(name: &str) -> Result<PathBuf> {
    let p = Path::new(name);
    if p.is_absolute() || name.contains('\0') {
        return Err(DevPanelError::Security(format!(
            "Unsafe archive entry blocked: '{name}'"
        )));
    }
    let mut clean = PathBuf::new();
    for c in p.components() {
        match c {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            _ => {
                return Err(DevPanelError::Security(format!(
                    "Archive path traversal blocked: '{name}'"
                )));
            }
        }
    }
    Ok(clean)
}

const MAX_ARCHIVE_FILE_BYTES: u64 = 512 * 1024 * 1024; // 512 MiB per extracted file
const MAX_ARCHIVE_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB total extracted data

pub fn create_zip_archive(sources: &[PathBuf], output_zip: &Path) -> Result<usize> {
    let out_canon = output_zip.canonicalize().ok();
    let file = File::create(output_zip)?;
    let mut zw = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut count = 0usize;
    for src in sources {
        let base_parent = src.parent().unwrap_or(Path::new("."));
        for entry in WalkDir::new(src).follow_links(false).into_iter().flatten() {
            let p = entry.path();
            if entry.file_type().is_file() {
                // Skip self-packing if output archive resides inside a source folder.
                if let Some(ref oc) = out_canon
                    && p.canonicalize().ok().as_ref() == Some(oc)
                {
                    continue;
                }
                let rel = p.strip_prefix(base_parent).unwrap_or(p);
                let name = rel.to_string_lossy().replace('\\', "/");
                zw.start_file(name, opts)
                    .map_err(|e| DevPanelError::Io(io::Error::other(e.to_string())))?;
                let mut f = File::open(p)?;
                io::copy(&mut f, &mut zw)?;
                count += 1;
            }
        }
    }
    zw.finish()
        .map_err(|e| DevPanelError::Io(io::Error::other(e.to_string())))?;
    Ok(count)
}

pub fn extract_zip_safe(zip_path: &Path, dest_dir: &Path) -> Result<usize> {
    fs::create_dir_all(dest_dir)?;
    let canon_dest = dest_dir
        .canonicalize()
        .map_err(|source| DevPanelError::IoPath {
            path: dest_dir.to_owned(),
            source,
        })?;
    let file = File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| DevPanelError::Validation(format!("Invalid ZIP archive: {e}")))?;
    if archive.len() > 20_000 {
        return Err(DevPanelError::Security(
            "Archive exceeds 20,000 entry safety limit.".into(),
        ));
    }
    let mut extracted = 0usize;
    let mut total_written = 0u64;
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| DevPanelError::Validation(format!("ZIP read error: {e}")))?;
        let entry_name = entry
            .name()
            .map_err(|e| DevPanelError::Validation(format!("Invalid ZIP entry name: {e}")))?;
        let rel = safe_archive_rel_path(&entry_name)?;
        if rel.as_os_str().is_empty() {
            continue;
        }
        let target = crate::security::path_safety::resolve_within_root(&canon_dest, &rel)?;
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
                let _ = crate::security::path_safety::resolve_within_root(&canon_dest, parent)?;
            }
            if let Ok(m) = fs::symlink_metadata(&target)
                && m.file_type().is_symlink()
            {
                return Err(DevPanelError::Security(
                    "Refusing to extract archive entry through existing symlink.".into(),
                ));
            }
            let remaining = MAX_ARCHIVE_TOTAL_BYTES.saturating_sub(total_written);
            let cap = MAX_ARCHIVE_FILE_BYTES.min(remaining);
            let mut out = File::create(&target)?;
            let mut limited = entry.take(cap.saturating_add(1));
            let copied = io::copy(&mut limited, &mut out)?;
            if copied > cap {
                let _ = fs::remove_file(&target);
                return Err(DevPanelError::Security(
                    "Archive exceeded extraction safety size cap.".into(),
                ));
            }
            total_written = total_written.saturating_add(copied);
            extracted += 1;
        }
    }
    Ok(extracted)
}

pub fn create_tar_gz_archive(sources: &[PathBuf], output_tgz: &Path) -> Result<usize> {
    let file = File::create(output_tgz)?;
    let enc = GzEncoder::new(file, Compression::default());
    let mut builder = tar::Builder::new(enc);
    builder.follow_symlinks(false);
    let mut count = 0usize;
    for src in sources {
        let Ok(meta) = fs::symlink_metadata(src) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = src
            .file_name()
            .ok_or_else(|| DevPanelError::Validation("Invalid source path".into()))?;
        if meta.is_dir() {
            builder.append_dir_all(name, src)?;
            count += 1;
        } else if meta.is_file() {
            builder.append_path_with_name(src, name)?;
            count += 1;
        }
    }
    let enc = builder.into_inner()?;
    enc.finish()?;
    Ok(count)
}

pub fn extract_tar_gz_safe(tgz_path: &Path, dest_dir: &Path) -> Result<usize> {
    fs::create_dir_all(dest_dir)?;
    let canon_dest = dest_dir
        .canonicalize()
        .map_err(|source| DevPanelError::IoPath {
            path: dest_dir.to_owned(),
            source,
        })?;
    let file = File::open(tgz_path)?;
    let dec = GzDecoder::new(file);
    let mut archive = tar::Archive::new(dec);
    let mut count = 0usize;
    let mut total_written = 0u64;
    for entry_res in archive.entries()? {
        if count >= 20_000 {
            return Err(DevPanelError::Security(
                "TAR archive exceeds 20,000 entry safety limit.".into(),
            ));
        }
        let entry = entry_res?;
        let rel = safe_archive_rel_path(&entry.path()?.to_string_lossy())?;
        if rel.as_os_str().is_empty() {
            continue;
        }
        let target = crate::security::path_safety::resolve_within_root(&canon_dest, &rel)?;
        if entry.header().entry_type().is_dir() {
            fs::create_dir_all(&target)?;
        } else if entry.header().entry_type().is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
                let _ = crate::security::path_safety::resolve_within_root(&canon_dest, parent)?;
            }
            if let Ok(m) = fs::symlink_metadata(&target)
                && m.file_type().is_symlink()
            {
                return Err(DevPanelError::Security(
                    "Refusing to extract TAR entry through existing symlink.".into(),
                ));
            }
            #[cfg(unix)]
            let mode = entry.header().mode().ok().map(|m| m & 0o755);
            let remaining = MAX_ARCHIVE_TOTAL_BYTES.saturating_sub(total_written);
            let cap = MAX_ARCHIVE_FILE_BYTES.min(remaining);
            let mut out = File::create(&target)?;
            let mut limited = entry.take(cap.saturating_add(1));
            let copied = io::copy(&mut limited, &mut out)?;
            if copied > cap {
                let _ = fs::remove_file(&target);
                return Err(DevPanelError::Security(
                    "TAR archive exceeded extraction safety size cap.".into(),
                ));
            }
            #[cfg(unix)]
            if let Some(m) = mode {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&target, fs::Permissions::from_mode(m));
            }
            total_written = total_written.saturating_add(copied);
            count += 1;
        }
    }
    Ok(count)
}

/// Returns `true` if `7z` binary is installed on the host PATH.
pub fn has_7z_cli() -> bool {
    std::process::Command::new("7z")
        .arg("--help")
        .output()
        .is_ok()
}

/// Non-destructive folder sync preview (copies missing or newer files; never deletes).
pub fn preview_folder_sync(src: &Path, dst: &Path) -> Result<Vec<(PathBuf, &'static str)>> {
    let ms = collect_rel_files(src)?;
    let md = collect_rel_files(dst).unwrap_or_default();
    let mut plan = Vec::new();
    for (rel, (sz, mtime)) in ms {
        match md.get(&rel) {
            None => plan.push((rel, "Copy (new)")),
            Some((dsz, dmtime)) if sz != *dsz || mtime > *dmtime => {
                plan.push((rel, "Update (newer/changed)"))
            }
            _ => {}
        }
    }
    Ok(plan)
}

pub fn apply_folder_sync(
    src: &Path,
    dst: &Path,
    plan: &[(PathBuf, &'static str)],
    confirmed: bool,
) -> Result<usize> {
    if !confirmed {
        return Err(DevPanelError::ConsentRequired(
            "Confirm folder sync preview before copying files.".into(),
        ));
    }
    let mut copied = 0usize;
    for (rel, _) in plan {
        let safe_rel = safe_archive_rel_path(&rel.to_string_lossy())?;
        let from = crate::security::path_safety::resolve_within_root(src, &safe_rel)?;
        let to = crate::security::path_safety::resolve_within_root(dst, &safe_rel)?;
        if let Ok(m) = fs::symlink_metadata(&to)
            && m.file_type().is_symlink()
        {
            return Err(DevPanelError::Security(
                "Refusing to overwrite symlink during folder sync.".into(),
            ));
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&from, &to)?;
        copied += 1;
    }
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_hashes_rename_and_safe_archives_work() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("a.txt");
        let b = tmp.path().join("b.txt");
        fs::write(&a, "one\ntwo\nthree\n").unwrap();
        fs::write(&b, "one\nTWO\nthree\nfour\n").unwrap();

        let d = diff_text_files(&a, &b).unwrap();
        assert!(
            d.iter()
                .any(|l| l.kind == DiffKind::Removed && l.text == "two")
        );
        assert!(
            d.iter()
                .any(|l| l.kind == DiffKind::Added && l.text == "four")
        );

        let h = hash_file_all(&a).unwrap();
        assert_eq!(h.sha256.len(), 64);
        assert_eq!(h.sha512.len(), 128);
        assert_eq!(h.md5_legacy.len(), 32);

        let z = tmp.path().join("bundle.zip");
        assert_eq!(create_zip_archive(&[a.clone(), b.clone()], &z).unwrap(), 2);
        let out = tmp.path().join("out");
        assert_eq!(extract_zip_safe(&z, &out).unwrap(), 2);
        assert!(out.join("a.txt").exists());

        assert!(safe_archive_rel_path("../evil.txt").is_err());
        assert!(safe_archive_rel_path("/etc/passwd").is_err());

        let rule = BatchRenameRule {
            prefix: "pre_".into(),
            sequential: true,
            start_index: 1,
            ..Default::default()
        };
        let prev = preview_batch_rename(&[a], &rule);
        assert_eq!(prev[0].new_name, "pre_a_001.txt");
        assert!(!prev[0].collision);

        #[cfg(unix)]
        {
            // Archives must not follow symlinks or overwrite symlink targets on extraction.
            let secret = tmp.path().join("secret.txt");
            fs::write(&secret, "top-secret").unwrap();
            let link = tmp.path().join("link.txt");
            std::os::unix::fs::symlink(&secret, &link).unwrap();
            let z_sym = tmp.path().join("sym.zip");
            assert_eq!(
                create_zip_archive(std::slice::from_ref(&link), &z_sym).unwrap(),
                0
            );
            let t_sym = tmp.path().join("sym.tar.gz");
            assert_eq!(
                create_tar_gz_archive(std::slice::from_ref(&link), &t_sym).unwrap(),
                0
            );

            let out_sym = tmp.path().join("out_sym");
            fs::create_dir_all(&out_sym).unwrap();
            std::os::unix::fs::symlink(&secret, out_sym.join("a.txt")).unwrap();
            assert!(extract_zip_safe(&z, &out_sym).is_err());
        }
    }
}
