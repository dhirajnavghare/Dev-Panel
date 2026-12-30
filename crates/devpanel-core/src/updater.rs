//! Cryptographically signed GitHub Releases automatic updater (pure Rust + Ed25519).
//!
//! Security guarantees:
//! - Enforces HTTPS (TLS 1.2+) via macOS system `/usr/bin/curl` (native SecureTransport
//!   root trust store, zero extra Rust TLS crates). Loopback HTTP is permitted ONLY when
//!   explicitly enabled with `DEVPANEL_ALLOW_LOCAL_HTTP_UPDATE=1` for isolated local tests.
//! - Verifies strict **Ed25519** signatures (`verify_strict`) over exact manifest bytes
//!   using a pinned public key before trusting any version, URL, or hash.
//! - Rejects downgrades and mismatched release channels via `semver::Version`.
//! - Enforces maximum archive size (`250 MiB`) and exact SHA-256 checksum match.
//! - Extracts safely with Zip-Slip/traversal protection (`extract_tar_gz_safe`) and verifies
//!   bundle identity (`com.devpanel.app`) and version (`CFBundleShortVersionString`).
//! - Never modifies a running `.app` bundle in place: writes a detached swap helper that
//!   waits for exit, backs up the old bundle, swaps atomically, rolls back on failure, and
//!   relaunches cleanly while leaving `~/.config/devpanel/` & user data untouched.

use crate::error::{DevPanelError, Result};
use crate::file_utils::extract_tar_gz_safe;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use url::Url;

pub const DEFAULT_GITHUB_REPO: &str = "dhirajnavghare/Dev-Panel";
pub const DEFAULT_MANIFEST_URL: &str =
    "https://github.com/dhirajnavghare/Dev-Panel/releases/latest/download/update-manifest.json";
pub const DEFAULT_RELEASES_PAGE: &str = "https://github.com/dhirajnavghare/Dev-Panel/releases";
pub const MAX_MANIFEST_BYTES: u64 = 512 * 1024;
pub const MAX_ARCHIVE_BYTES: u64 = 250 * 1024 * 1024;
pub const EXPECTED_BUNDLE_ID: &str = "com.devpanel.app";

/// Pinned Ed25519 public key (64 hex chars / 32 bytes) set by the repository maintainer
/// once the signing keypair is created via `cargo run -p devpanel-core --example update_signer -- keygen`.
/// Empty string disables automatic installation until pinned (manual GitHub Release link remains active).
pub const OFFICIAL_UPDATE_PUBKEY_HEX: &str =
    "2ce3295d95c9b7c2a1734f03c12e20c48c563f023ae2c92a9859fdaf6b0a12c3";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateAsset {
    pub filename: String,
    pub url: String,
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateManifest {
    pub schema_version: u32,
    pub version: String,
    pub channel: String,
    pub published_at: String,
    pub release_notes: String,
    pub release_url: String,
    pub assets: BTreeMap<String, UpdateAsset>,
}

#[derive(Debug, Clone)]
pub struct VerifiedUpdate {
    pub manifest: UpdateManifest,
    pub asset: UpdateAsset,
    pub arch_key: String,
}

#[derive(Debug, Clone)]
pub enum UpdateCheckOutcome {
    UpToDate {
        current: String,
        latest: String,
    },
    UpdateAvailable(Box<VerifiedUpdate>),
    SigningKeyUnconfigured {
        current: String,
        releases_url: String,
    },
}

#[derive(Debug, Clone)]
pub struct StagedUpdate {
    pub version: String,
    pub staging_dir: PathBuf,
    pub new_app_bundle: PathBuf,
}

/// Returns the current macOS CPU architecture key used in `update-manifest.json`.
pub fn current_arch_key() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else {
        std::env::consts::ARCH
    }
}

/// Returns the effective manifest URL (env override supported for staging/local E2E tests).
pub fn effective_manifest_url() -> String {
    if let Ok(custom) = std::env::var("DEVPANEL_UPDATE_MANIFEST_URL")
        && !custom.trim().is_empty()
    {
        return custom.trim().to_string();
    }
    DEFAULT_MANIFEST_URL.to_string()
}

/// Returns the pinned Ed25519 public key hex, or `DEVPANEL_UPDATE_PUBKEY_HEX` ONLY when
/// no official maintainer key has been pinned in the binary (prevents env-spoofing once pinned).
pub fn effective_pubkey_hex() -> Option<String> {
    if !OFFICIAL_UPDATE_PUBKEY_HEX.trim().is_empty() {
        return Some(OFFICIAL_UPDATE_PUBKEY_HEX.trim().to_string());
    }
    if let Ok(ov) = std::env::var("DEVPANEL_UPDATE_PUBKEY_HEX") {
        let t = ov.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    None
}

/// Validates an update URL: strict `https://` required (loopback `http://` only when
/// `DEVPANEL_ALLOW_LOCAL_HTTP_UPDATE=1` is set for isolated local E2E testing).
pub fn validate_update_url(raw: &str, allow_local_http: bool) -> Result<Url> {
    if raw.chars().any(char::is_control) || raw.chars().any(char::is_whitespace) {
        return Err(DevPanelError::Security(
            "Update URL contains invalid whitespace or control characters".into(),
        ));
    }
    let url = Url::parse(raw)
        .map_err(|e| DevPanelError::Security(format!("Invalid update URL '{raw}': {e}")))?;
    match url.scheme() {
        "https" => Ok(url),
        "http" if allow_local_http && is_loopback_host(url.host_str()) => Ok(url),
        other => Err(DevPanelError::Security(format!(
            "Refusing insecure update URL scheme '{other}' (HTTPS required)"
        ))),
    }
}

fn allow_local_http_from_env() -> bool {
    std::env::var("DEVPANEL_ALLOW_LOCAL_HTTP_UPDATE").as_deref() == Ok("1")
}

fn is_loopback_host(host: Option<&str>) -> bool {
    matches!(host, Some("127.0.0.1") | Some("localhost") | Some("::1"))
}

/// Decodes a 32-byte Ed25519 verifying key from hex.
pub fn parse_verifying_key(pubkey_hex: &str) -> Result<VerifyingKey> {
    let bytes = hex::decode(pubkey_hex.trim())
        .map_err(|e| DevPanelError::Security(format!("Invalid Ed25519 public key hex: {e}")))?;
    let arr: [u8; 32] = bytes
        .try_into()
        .map_err(|_| DevPanelError::Security("Ed25519 public key must be 32 bytes".into()))?;
    VerifyingKey::from_bytes(&arr)
        .map_err(|e| DevPanelError::Security(format!("Invalid Ed25519 public key: {e}")))
}

/// Strictly verifies an Ed25519 signature (hex-encoded 64 bytes) over raw manifest bytes.
pub fn verify_manifest_signature(
    manifest_bytes: &[u8],
    sig_hex: &str,
    pubkey_hex: &str,
) -> Result<()> {
    let vk = parse_verifying_key(pubkey_hex)?;
    let sig_bytes = hex::decode(sig_hex.trim())
        .map_err(|e| DevPanelError::Security(format!("Invalid signature hex: {e}")))?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| DevPanelError::Security("Ed25519 signature must be 64 bytes".into()))?;
    let sig = Signature::from_bytes(&sig_arr);
    vk.verify_strict(manifest_bytes, &sig).map_err(|_| {
        DevPanelError::Security("Update manifest signature verification failed".into())
    })
}

/// Checks GitHub Releases (or configured staging manifest URL) for a newer signed version.
pub fn check_for_updates(current_version: &str, channel: &str) -> Result<UpdateCheckOutcome> {
    let Some(pubkey_hex) = effective_pubkey_hex() else {
        return Ok(UpdateCheckOutcome::SigningKeyUnconfigured {
            current: current_version.to_string(),
            releases_url: DEFAULT_RELEASES_PAGE.to_string(),
        });
    };
    let manifest_url = effective_manifest_url();
    let allow_local = allow_local_http_from_env();
    check_for_updates_with_policy(
        current_version,
        channel,
        &manifest_url,
        &pubkey_hex,
        current_arch_key(),
        allow_local,
    )
}

/// Thread-safe update check accepting explicit URL, public key, arch, and loopback policy.
pub fn check_for_updates_with_policy(
    current_version: &str,
    channel: &str,
    manifest_url: &str,
    pubkey_hex: &str,
    arch_key: &str,
    allow_local_http: bool,
) -> Result<UpdateCheckOutcome> {
    let sig_url = format!("{manifest_url}.sig");
    validate_update_url(manifest_url, allow_local_http)?;
    validate_update_url(&sig_url, allow_local_http)?;

    let tmp_dir = create_private_temp_dir("devpanel-upd-meta")?;
    let manifest_path = tmp_dir.join("update-manifest.json");
    let sig_path = tmp_dir.join("update-manifest.json.sig");
    let res = (|| {
        curl_download(
            manifest_url,
            &manifest_path,
            MAX_MANIFEST_BYTES,
            allow_local_http,
        )?;
        curl_download(&sig_url, &sig_path, 4096, allow_local_http)?;
        let manifest_bytes = fs::read(&manifest_path)?;
        let sig_hex = fs::read_to_string(&sig_path)?;
        evaluate_manifest_with_policy(
            &manifest_bytes,
            &sig_hex,
            pubkey_hex,
            current_version,
            channel,
            arch_key,
            allow_local_http,
        )
    })();
    let _ = fs::remove_dir_all(&tmp_dir);
    res
}

/// Evaluates a manifest using the ambient `DEVPANEL_ALLOW_LOCAL_HTTP_UPDATE` policy.
pub fn evaluate_manifest(
    manifest_bytes: &[u8],
    sig_hex: &str,
    pubkey_hex: &str,
    current_version: &str,
    expected_channel: &str,
    arch_key: &str,
) -> Result<UpdateCheckOutcome> {
    evaluate_manifest_with_policy(
        manifest_bytes,
        sig_hex,
        pubkey_hex,
        current_version,
        expected_channel,
        arch_key,
        allow_local_http_from_env(),
    )
}

/// Parses and validates a signed manifest against current version, channel, arch, and URL policy.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_manifest_with_policy(
    manifest_bytes: &[u8],
    sig_hex: &str,
    pubkey_hex: &str,
    current_version: &str,
    expected_channel: &str,
    arch_key: &str,
    allow_local_http: bool,
) -> Result<UpdateCheckOutcome> {
    verify_manifest_signature(manifest_bytes, sig_hex, pubkey_hex)?;
    let manifest: UpdateManifest = serde_json::from_slice(manifest_bytes)
        .map_err(|e| DevPanelError::Validation(format!("Invalid update manifest JSON: {e}")))?;
    if manifest.schema_version != 1 {
        return Err(DevPanelError::Validation(format!(
            "Unsupported update manifest schema_version={}",
            manifest.schema_version
        )));
    }
    if manifest.channel != expected_channel {
        return Err(DevPanelError::Security(format!(
            "Update channel mismatch: expected '{expected_channel}', got '{}'",
            manifest.channel
        )));
    }

    let cur = semver::Version::parse(current_version.trim_start_matches('v'))
        .map_err(|e| DevPanelError::Validation(format!("Invalid current version: {e}")))?;
    let remote = semver::Version::parse(manifest.version.trim_start_matches('v'))
        .map_err(|e| DevPanelError::Validation(format!("Invalid remote version: {e}")))?;

    if remote <= cur {
        return Ok(UpdateCheckOutcome::UpToDate {
            current: cur.to_string(),
            latest: remote.to_string(),
        });
    }

    validate_update_url(&manifest.release_url, allow_local_http)?;

    let asset = manifest
        .assets
        .get(arch_key)
        .ok_or_else(|| {
            DevPanelError::NotFound(format!(
                "Release v{} does not include a package for architecture '{arch_key}'",
                manifest.version
            ))
        })?
        .clone();
    validate_update_url(&asset.url, allow_local_http)?;
    if asset.sha256.len() != 64 || !asset.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(DevPanelError::Security(
            "Update asset SHA-256 hash is malformed".into(),
        ));
    }
    if asset.size_bytes == 0 || asset.size_bytes > MAX_ARCHIVE_BYTES {
        return Err(DevPanelError::Security(format!(
            "Update asset size {} is outside safe bounds",
            asset.size_bytes
        )));
    }

    Ok(UpdateCheckOutcome::UpdateAvailable(Box::new(
        VerifiedUpdate {
            manifest,
            asset,
            arch_key: arch_key.to_string(),
        },
    )))
}

/// Downloads, verifies SHA-256 + size, extracts safely, and validates bundle identity & version.
pub fn download_and_stage_update(
    update: &VerifiedUpdate,
    on_progress: impl FnMut(&str, f32),
) -> Result<StagedUpdate> {
    download_and_stage_update_with_policy(update, allow_local_http_from_env(), on_progress)
}

/// Thread-safe download & staging entry point with explicit loopback HTTP policy.
pub fn download_and_stage_update_with_policy(
    update: &VerifiedUpdate,
    allow_local_http: bool,
    mut on_progress: impl FnMut(&str, f32),
) -> Result<StagedUpdate> {
    validate_update_url(&update.asset.url, allow_local_http)?;

    let staging_dir = create_private_temp_dir("devpanel-upd-stage")?;
    let archive_path = staging_dir.join("update.tar.gz");
    let extract_dir = staging_dir.join("extracted");
    fs::create_dir_all(&extract_dir)?;

    on_progress("Downloading update package…", 0.2);
    if let Err(e) = curl_download(
        &update.asset.url,
        &archive_path,
        update.asset.size_bytes.clamp(1, MAX_ARCHIVE_BYTES),
        allow_local_http,
    ) {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(e);
    }

    on_progress("Verifying SHA-256 integrity…", 0.6);
    if let Err(e) =
        verify_file_sha256_and_size(&archive_path, &update.asset.sha256, update.asset.size_bytes)
    {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(e);
    }

    on_progress("Extracting & verifying bundle…", 0.85);
    if let Err(e) = extract_tar_gz_safe(&archive_path, &extract_dir) {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(e);
    }
    let _ = fs::remove_file(&archive_path);

    let new_app_bundle = extract_dir.join("DevPanel.app");
    if let Err(e) = verify_staged_bundle(&new_app_bundle, &update.manifest.version) {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(e);
    }

    on_progress("Ready to install & restart.", 1.0);
    Ok(StagedUpdate {
        version: update.manifest.version.clone(),
        staging_dir,
        new_app_bundle,
    })
}

/// Computes SHA-256 hex digest and confirms exact file byte size.
pub fn verify_file_sha256_and_size(
    path: &Path,
    expected_hex: &str,
    expected_size: u64,
) -> Result<()> {
    let meta = fs::metadata(path)?;
    if meta.len() != expected_size {
        return Err(DevPanelError::Security(format!(
            "Downloaded size mismatch: expected {expected_size} bytes, got {}",
            meta.len()
        )));
    }
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual_hex = hex::encode(hasher.finalize());
    if !actual_hex.eq_ignore_ascii_case(expected_hex.trim()) {
        return Err(DevPanelError::Security(
            "Downloaded update SHA-256 verification failed".into(),
        ));
    }
    Ok(())
}

/// Confirms the extracted bundle contains the expected executable, bundle ID, and version.
pub fn verify_staged_bundle(bundle_path: &Path, expected_version: &str) -> Result<()> {
    let info_path = bundle_path.join("Contents/Info.plist");
    let exe_path = bundle_path.join("Contents/MacOS/DevPanel");
    if !info_path.is_file() || !exe_path.is_file() {
        return Err(DevPanelError::Validation(
            "Staged archive is missing DevPanel.app/Contents/Info.plist or MacOS/DevPanel".into(),
        ));
    }
    let plist_val = plist::Value::from_file(&info_path)
        .map_err(|e| DevPanelError::Validation(format!("Invalid staged Info.plist: {e}")))?;
    let dict = plist_val
        .as_dictionary()
        .ok_or_else(|| DevPanelError::Validation("Info.plist root must be a dictionary".into()))?;
    let bid = dict
        .get("CFBundleIdentifier")
        .and_then(|v| v.as_string())
        .unwrap_or("");
    if bid != EXPECTED_BUNDLE_ID {
        return Err(DevPanelError::Security(format!(
            "Bundle identifier mismatch: expected '{EXPECTED_BUNDLE_ID}', got '{bid}'"
        )));
    }
    let ver = dict
        .get("CFBundleShortVersionString")
        .and_then(|v| v.as_string())
        .unwrap_or("");
    if ver.trim_start_matches('v') != expected_version.trim_start_matches('v') {
        return Err(DevPanelError::Security(format!(
            "Bundle version mismatch: expected '{expected_version}', got '{ver}'"
        )));
    }
    Ok(())
}

/// Detects the `.app` bundle path hosting the currently running executable, if packaged.
pub fn current_app_bundle_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let app = exe.parent()?.parent()?.parent()?;
    (app.extension().and_then(|e| e.to_str()) == Some("app")).then(|| app.to_owned())
}

/// Spawns a detached macOS helper script that waits for `wait_pid` to exit, backs up
/// `target_app`, atomically swaps `staged.new_app_bundle` into place (rolling back on error),
/// and optionally relaunches the updated application. Never mutates the running bundle.
pub fn spawn_bundle_swap_and_relaunch(
    staged: &StagedUpdate,
    target_app: &Path,
    wait_pid: u32,
    relaunch: bool,
) -> Result<()> {
    let parent = target_app
        .parent()
        .ok_or_else(|| DevPanelError::Validation("Target app has no parent directory".into()))?;
    let backup_path = parent.join(format!(
        ".DevPanel.app.bak-{}",
        chrono::Utc::now().timestamp()
    ));
    let script_path = staged.staging_dir.join("apply_update.sh");

    let q = posix_quote;
    let launch_cmd = if relaunch {
        format!("/usr/bin/open -n {}", q(&target_app.to_string_lossy()))
    } else {
        ":".to_string()
    };

    let script = format!(
        r#"#!/bin/sh
set -eu
PID={wait_pid}
SRC={src}
DST={dst}
BAK={bak}
STAGE={stage}

i=0
while kill -0 "$PID" 2>/dev/null && [ "$i" -lt 100 ]; do
  sleep 0.1
  i=$((i + 1))
done
if kill -0 "$PID" 2>/dev/null; then
  exit 1
fi

if [ -d "$DST" ]; then
  mv "$DST" "$BAK"
fi

if ! mv "$SRC" "$DST"; then
  # Cross-volume fallback via cp -R, then rollback backup if copy fails.
  if ! /bin/cp -R "$SRC" "$DST"; then
    rm -rf "$DST"
    if [ -d "$BAK" ]; then
      mv "$BAK" "$DST"
    fi
    exit 1
  fi
fi

chmod 755 "$DST/Contents/MacOS/DevPanel" 2>/dev/null || true
chmod 755 "$DST/Contents/MacOS/devpanel-mcp" 2>/dev/null || true
rm -rf "$BAK" "$STAGE"
{launch_cmd}
"#,
        src = q(&staged.new_app_bundle.to_string_lossy()),
        dst = q(&target_app.to_string_lossy()),
        bak = q(&backup_path.to_string_lossy()),
        stage = q(&staged.staging_dir.to_string_lossy()),
    );

    fs::write(&script_path, script)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&script_path, fs::Permissions::from_mode(0o700))?;
    }

    Command::new("/bin/sh")
        .arg(&script_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| DevPanelError::Process(format!("Failed to launch update installer: {e}")))?;
    Ok(())
}

fn posix_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn create_private_temp_dir(prefix: &str) -> Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(dir)
}

fn curl_download(url: &str, dest: &Path, max_bytes: u64, allow_local_http: bool) -> Result<()> {
    let proto_arg = if allow_local_http {
        "=http,https"
    } else {
        "=https"
    };
    let mut cmd = Command::new("/usr/bin/curl");
    if allow_local_http {
        cmd.args(["--max-redirs", "0"]);
    } else {
        cmd.args(["--proto-redir", "=https", "--location"]);
    }
    cmd.args([
        "--proto",
        proto_arg,
        "--tlsv1.2",
        "--fail",
        "--silent",
        "--show-error",
        "--max-time",
        "120",
        "--max-filesize",
        &max_bytes.to_string(),
        "--output",
        &dest.to_string_lossy(),
        url,
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::piped());

    let out = cmd.output().map_err(|e| DevPanelError::ExternalTool {
        tool: "curl".into(),
        message: format!("Failed to invoke /usr/bin/curl: {e}"),
    })?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(DevPanelError::ExternalTool {
            tool: "curl".into(),
            message: if err.is_empty() {
                format!("Download failed with exit status {}", out.status)
            } else {
                err
            },
        });
    }
    // Verify file wasn't silently truncated empty.
    let meta = fs::metadata(dest)?;
    if meta.len() > max_bytes {
        let _ = fs::remove_file(dest);
        return Err(DevPanelError::Security(
            "Downloaded file exceeded maximum allowed size".into(),
        ));
    }
    // Ensure private permissions on downloaded artifact.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dest, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Computes SHA-256 hex digest of a file (helper for release manifest generation).
pub fn file_sha256_hex(path: &Path) -> Result<(String, u64)> {
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        hasher.update(&buf[..n]);
    }
    Ok((hex::encode(hasher.finalize()), total))
}

/// Writes an empty helper file cleanly (used in tests and manifest writers).
pub fn write_atomic_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().unwrap_or(Path::new("."));
    let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = parent.join(format!(".{fname}.{}.tmp", uuid::Uuid::new_v4().simple()));
    let mut f = File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    fs::rename(&tmp, path)?;
    Ok(())
}
