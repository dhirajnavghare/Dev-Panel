# Free Direct macOS Distribution & Signed Auto-Updates

DevPanel is distributed directly from the official website (**not** the Apple App Store) using **100% free, open-source infrastructure** — GitHub Releases, GitHub Actions, ad-hoc signing, and pure-Rust **Ed25519** cryptographic update signatures. No paid Apple Developer Program membership is required to build, ship, or update DevPanel.

---

## 1. Stable Website Download Links

Always-up-to-date download URLs backed by GitHub Releases (`releases/latest/download/`):

- **Apple Silicon (M1/M2/M3/M4, macOS 13+):**
  `https://github.com/dhirajnavghare/Dev-Panel/releases/latest/download/DevPanel-macos-arm64.dmg`
- **Intel Mac (`x86_64`, macOS 13+):**
  `https://github.com/dhirajnavghare/Dev-Panel/releases/latest/download/DevPanel-macos-x86_64.dmg`
- **All Releases & Checksums:**
  `https://github.com/dhirajnavghare/Dev-Panel/releases`

Every release also publishes versioned archives (`DevPanel-vX.Y.Z-macos-<arch>.dmg` and `.tar.gz`), `SHA256SUMS.txt`, a CycloneDX SBOM (`.cdx.json`), `update-manifest.json`, and `update-manifest.json.sig`.

---

## 2. Installing & Opening on macOS (Without Paid Notarization)

Because free open-source builds use **ad-hoc signing (`-`)** rather than a paid Apple Developer ID certificate and Apple notarization, macOS Gatekeeper may display an *"unidentified developer"* or *"Apple could not verify"* dialog on first launch.

**Legitimate macOS installation steps (do NOT disable Gatekeeper globally):**

1. Download the `.dmg` matching your Mac (`arm64` for Apple Silicon, `x86_64` for Intel).
2. Double-click the `.dmg` and drag **DevPanel.app** into **Applications**.
3. Try opening **DevPanel** from **Applications** (if macOS blocks the first launch, dismiss the dialog).
4. Open **System Settings → Privacy & Security**, scroll to **Security**, and click **Open Anyway** next to **DevPanel**.
5. Confirm **Open** once. Subsequent launches open normally.

> Note: DevPanel never advises running `spctl --master-disable` or disabling macOS security protections.

---

## 3. How Signed Automatic Updates Work

DevPanel checks `update-manifest.json` and `update-manifest.json.sig` from GitHub Releases over **HTTPS (TLS 1.2+)** via macOS `/usr/bin/curl` (using the native system certificate trust store).

Before presenting or installing any update, `devpanel_core::updater` enforces:

1. **Strict HTTPS URL validation** (no `http://`, `file://`, whitespace, or control chars).
2. **Ed25519 strict signature verification** (`verify_strict`) over raw manifest bytes against the pinned `OFFICIAL_UPDATE_PUBKEY_HEX`.
3. **SemVer downgrade & channel protection** (`remote.version > current_version` and matching channel `stable`).
4. **Size & SHA-256 verification** (bounded to `250 MiB`, exact byte size & SHA-256 digest required).
5. **Safe extraction & bundle validation** (Zip-Slip / traversal-safe `extract_tar_gz_safe`, verifies `CFBundleIdentifier == "com.devpanel.app"` and matching `CFBundleShortVersionString`).
6. **Atomic out-of-process swap with rollback**: a detached helper waits for DevPanel to exit, backs up the old `.app`, swaps in the verified bundle (cross-volume copy fallback), rolls back on failure, cleans up temp files, and relaunches the new version. User data in `~/.config/devpanel/` and `~/Library/Application Support/DevPanel/` is never touched.

---

## 4. One-Time Maintainer Setup for Signed Auto-Updates

Generate a free Ed25519 signing keypair locally (never commit the private key):

```bash
cargo run -p devpanel-core --example update_signer -- keygen
```

1. Copy the **PRIVATE KEY** hex into your GitHub repository secret:
   **Settings → Secrets and variables → Actions → `DEVPANEL_UPDATE_SIGNING_KEY`**
2. Paste the **PUBLIC KEY** hex into `OFFICIAL_UPDATE_PUBKEY_HEX` in `crates/devpanel-core/src/updater.rs` and commit it.
3. Push a version tag matching `Cargo.toml` (e.g., `git tag v0.2.0 && git push origin v0.2.0`).

GitHub Actions (`.github/workflows/release.yml`) automatically:
- Builds **Apple Silicon (`macos-15`)** and **Intel (`macos-15-intel`)** Release bundles (note: GitHub has announced Intel macOS runners are scheduled for retirement in late 2027).
- Packages `.dmg` and `.tar.gz`, generates `SHA256SUMS.txt` and CycloneDX SBOM.
- Generates and Ed25519-signs `update-manifest.json` + `update-manifest.json.sig`.
- Creates a GitHub Release with both versioned files and unversioned `DevPanel-macos-<arch>.dmg` latest aliases.

Until `OFFICIAL_UPDATE_PUBKEY_HEX` is pinned, in-app **Check for Updates** honestly reports that signing keys are not yet configured and links directly to GitHub Releases.

---

## 5. Future Upgrade to Developer ID Signing & Notarization

No application or updater redesign is required if you purchase an Apple Developer account later. Simply add these GitHub Actions secrets:

- `APPLE_CERTIFICATE_BASE64` (Developer ID Application `.p12`)
- `APPLE_CERTIFICATE_PASSWORD`
- `APPLE_SIGNING_IDENTITY` (`Developer ID Application: Name (TEAMID)`)
- `APPLE_ID`
- `APPLE_TEAM_ID`
- `APPLE_APP_PASSWORD` (app-specific password for `notarytool`)

`.github/workflows/release.yml` automatically detects them, switches from ad-hoc (`-`) to hardened Developer ID signing, submits to `xcrun notarytool`, staples the ticket, and ships notarized `.dmg` and `.tar.gz` assets with the exact same Ed25519 update manifest flow.
