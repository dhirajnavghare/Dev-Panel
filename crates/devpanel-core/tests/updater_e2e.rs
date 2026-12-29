//! End-to-end signed auto-updater verification:
//! - Rejects tampered signatures, insecure URLs, channel mismatches, downgrades, and bad SHA-256.
//! - Spins up a real loopback HTTP release server serving an Ed25519-signed `update-manifest.json`
//!   and a real `.tar.gz` containing a newer `DevPanel.app` (`0.2.0`).
//! - Performs full detection → download → signature + SHA-256 check → safe extract → atomic swap
//!   over an existing `0.1.0` bundle while preserving user configuration files untouched.

use devpanel_core::file_utils::create_tar_gz_archive;
use devpanel_core::updater::{
    UpdateAsset, UpdateCheckOutcome, UpdateManifest, check_for_updates_with_policy,
    download_and_stage_update_with_policy, evaluate_manifest_with_policy, file_sha256_hex,
    spawn_bundle_swap_and_relaunch, validate_update_url,
};
use ed25519_dalek::{Signer, SigningKey};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

fn build_mock_app_bundle(parent: &Path, version: &str) -> std::path::PathBuf {
    let app = parent.join("DevPanel.app");
    let macos = app.join("Contents/MacOS");
    fs::create_dir_all(&macos).unwrap();
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>com.devpanel.app</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
  <key>CFBundleExecutable</key><string>DevPanel</string>
</dict></plist>"#
    );
    fs::write(app.join("Contents/Info.plist"), plist).unwrap();
    let exe = macos.join("DevPanel");
    fs::write(&exe, format!("#!/bin/sh\necho {version}\n")).unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
    let mcp = macos.join("devpanel-mcp");
    fs::write(&mcp, "#!/bin/sh\necho mcp\n").unwrap();
    fs::set_permissions(&mcp, fs::Permissions::from_mode(0o755)).unwrap();
    app
}

#[test]
fn rejects_insecure_urls_tampered_sigs_downgrades_and_channel_mismatch() {
    assert!(validate_update_url("http://evil.example/a.tar.gz", false).is_err());
    assert!(validate_update_url("http://evil.example/a.tar.gz", true).is_err());
    assert!(validate_update_url("file:///etc/passwd", true).is_err());
    assert!(
        validate_update_url(
            "https://github.com/dhirajnavghare/Dev-Panel/releases",
            false
        )
        .is_ok()
    );
    assert!(validate_update_url("http://127.0.0.1:8080/m.json", true).is_ok());
    assert!(validate_update_url("http://127.0.0.1:8080/m.json", false).is_err());

    let mut rng = rand::rng();
    let sk = SigningKey::generate(&mut rng);
    let pk_hex = hex::encode(sk.verifying_key().to_bytes());
    let mut assets = BTreeMap::new();
    assets.insert(
        "arm64".into(),
        UpdateAsset {
            filename: "DevPanel.tar.gz".into(),
            url: "https://github.com/dhirajnavghare/Dev-Panel/releases/download/v0.2.0/DevPanel.tar.gz".into(),
            sha256: "a".repeat(64),
            size_bytes: 1024,
        },
    );
    let manifest = UpdateManifest {
        schema_version: 1,
        version: "0.0.9".into(),
        channel: "stable".into(),
        published_at: "2026-12-29T00:00:00Z".into(),
        release_notes: "Old release".into(),
        release_url: "https://github.com/dhirajnavghare/Dev-Panel/releases/tag/v0.0.9".into(),
        assets,
    };
    let bytes = serde_json::to_vec(&manifest).unwrap();
    let sig_hex = hex::encode(sk.sign(&bytes).to_bytes());

    // Tampered payload rejected.
    let mut bad = bytes.clone();
    bad[0] = b' ';
    assert!(
        evaluate_manifest_with_policy(&bad, &sig_hex, &pk_hex, "0.1.0", "stable", "arm64", false)
            .is_err()
    );

    // Downgrade returns UpToDate (never installs older version).
    match evaluate_manifest_with_policy(
        &bytes, &sig_hex, &pk_hex, "0.1.0", "stable", "arm64", false,
    )
    .unwrap()
    {
        UpdateCheckOutcome::UpToDate { current, latest } => {
            assert_eq!(current, "0.1.0");
            assert_eq!(latest, "0.0.9");
        }
        other => panic!("expected UpToDate, got {other:?}"),
    }

    // Channel mismatch rejected.
    assert!(
        evaluate_manifest_with_policy(&bytes, &sig_hex, &pk_hex, "0.1.0", "beta", "arm64", false)
            .is_err()
    );
}

#[test]
fn end_to_end_signed_upgrade_from_0_1_0_to_0_2_0_preserves_user_data() {
    let work = tempfile::tempdir().unwrap();
    let install_root = work.path().join("Applications");
    let build_root = work.path().join("build");
    let config_root = work.path().join("user_config");
    fs::create_dir_all(&install_root).unwrap();
    fs::create_dir_all(&build_root).unwrap();
    fs::create_dir_all(config_root.join("projects")).unwrap();

    // Seed user config & project data simulating an existing user install.
    let cfg_file = config_root.join("config.toml");
    let proj_file = config_root.join("projects/my-api.toml");
    fs::write(
        &cfg_file,
        "schema_version = 1\n[general]\ntheme = \"light\"\n",
    )
    .unwrap();
    fs::write(&proj_file, "id = \"demo\"\nname = \"My API\"\n").unwrap();

    // Install older 0.1.0 bundle.
    let installed_app = build_mock_app_bundle(&install_root, "0.1.0");
    let old_ver = String::from_utf8(
        Command::new(installed_app.join("Contents/MacOS/DevPanel"))
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert_eq!(old_ver.trim(), "0.1.0");

    // Package newer 0.2.0 bundle into a real tar.gz archive.
    let new_app_src = build_mock_app_bundle(&build_root, "0.2.0");
    let archive_path = work.path().join("DevPanel-0.2.0-macos-arm64.tar.gz");
    create_tar_gz_archive(&[new_app_src], &archive_path).unwrap();
    let archive_bytes = fs::read(&archive_path).unwrap();
    let (sha256, size_bytes) = file_sha256_hex(&archive_path).unwrap();

    // Start local HTTP release server with dummy port first to populate URLs cleanly.
    let mut rng = rand::rng();
    let sk = SigningKey::generate(&mut rng);
    let pk_hex = hex::encode(sk.verifying_key().to_bytes());
    let temp_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = temp_listener.local_addr().unwrap().port();
    drop(temp_listener);

    let arch_key = "arm64";
    let asset_url = format!("http://127.0.0.1:{port}/DevPanel-0.2.0-macos-arm64.tar.gz");
    let manifest_url = format!("http://127.0.0.1:{port}/update-manifest.json");
    let mut assets = BTreeMap::new();
    assets.insert(
        arch_key.into(),
        UpdateAsset {
            filename: "DevPanel-0.2.0-macos-arm64.tar.gz".into(),
            url: asset_url,
            sha256,
            size_bytes,
        },
    );
    let manifest = UpdateManifest {
        schema_version: 1,
        version: "0.2.0".into(),
        channel: "stable".into(),
        published_at: "2026-12-29T16:00:00Z".into(),
        release_notes: "- Faster startup\n- Signed auto-updates".into(),
        release_url: format!("http://127.0.0.1:{port}/releases/v0.2.0"),
        assets,
    };
    let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
    let sig_hex = format!("{}\n", hex::encode(sk.sign(&manifest_bytes).to_bytes()));

    // Verify server listener binds cleanly on that exact port.
    let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
    let routes = Arc::new(vec![
        ("/update-manifest.json".to_string(), manifest_bytes),
        (
            "/update-manifest.json.sig".to_string(),
            sig_hex.into_bytes(),
        ),
        (
            "/DevPanel-0.2.0-macos-arm64.tar.gz".to_string(),
            archive_bytes,
        ),
    ]);
    let stop_srv = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_srv_t = stop_srv.clone();
    listener.set_nonblocking(true).unwrap();
    let srv = thread::spawn(move || {
        while !stop_srv_t.load(std::sync::atomic::Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut s, _)) => {
                    let _ = s.set_nonblocking(false);
                    let mut req_buf = [0u8; 4096];
                    let Ok(n) = s.read(&mut req_buf) else {
                        continue;
                    };
                    let req = String::from_utf8_lossy(&req_buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");
                    if let Some((_, body)) = routes.iter().find(|(p, _)| p == path) {
                        let hdr = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = s.write_all(hdr.as_bytes());
                        let _ = s.write_all(body);
                    } else {
                        let _ = s.write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    // 1. Check for updates against live loopback server.
    let outcome =
        check_for_updates_with_policy("0.1.0", "stable", &manifest_url, &pk_hex, arch_key, true)
            .expect("check_for_updates failed");
    let UpdateCheckOutcome::UpdateAvailable(upd) = outcome else {
        panic!("expected UpdateAvailable, got {outcome:?}");
    };
    assert_eq!(upd.manifest.version, "0.2.0");

    // 2. Corrupted SHA-256 must fail download validation.
    let mut bad_upd = (*upd).clone();
    bad_upd.asset.sha256 = "0".repeat(64);
    assert!(download_and_stage_update_with_policy(&bad_upd, true, |_, _| {}).is_err());

    // 3. Valid download, SHA-256, safe extract, bundle ID & version check.
    let staged = download_and_stage_update_with_policy(&upd, true, |_, _| {})
        .expect("valid staged update should succeed");
    assert_eq!(staged.version, "0.2.0");

    // 4. Spawn atomic out-of-process bundle swap waiting on a short-lived child PID.
    let mut sleeper = Command::new("/bin/sleep").arg("0.2").spawn().unwrap();
    let wait_pid = sleeper.id();
    spawn_bundle_swap_and_relaunch(&staged, &installed_app, wait_pid, false).unwrap();
    let _ = sleeper.wait();

    // Wait up to 5s for swap script to replace bundle and clean up staging dir.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut upgraded = String::new();
    while Instant::now() < deadline {
        if !staged.staging_dir.exists()
            && let Ok(out) = Command::new(installed_app.join("Contents/MacOS/DevPanel")).output()
        {
            upgraded = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if upgraded == "0.2.0" {
                break;
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
    stop_srv.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = srv.join();
    assert_eq!(upgraded, "0.2.0", "bundle should have upgraded to 0.2.0");

    // 5. Confirm user settings & projects remained 100% intact.
    assert_eq!(
        fs::read_to_string(&cfg_file).unwrap(),
        "schema_version = 1\n[general]\ntheme = \"light\"\n"
    );
    assert_eq!(
        fs::read_to_string(&proj_file).unwrap(),
        "id = \"demo\"\nname = \"My API\"\n"
    );
}
