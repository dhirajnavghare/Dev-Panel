# DevPanel Known Limitations & Platform Notes

This document lists genuine macOS platform restrictions, optional tool dependencies, and external environment limitations honestly.

## macOS Platform & Permission Restrictions

1. **Window Position Restoration (Workspace Manager)**
   - App launching works without special permissions via `open -a`.
   - Moving/resizing other applications' windows across displays requires macOS **Accessibility** permission (`Privacy_Accessibility`). DevPanel stores layout hints cleanly and explicitly distinguishes app launching from window positioning rather than attempting silent Accessibility automation.
2. **Global Shortcuts (`Option+Space`, `Option+Shift+Space`)**
   - Uses macOS Carbon `RegisterEventHotKey` via `global-hotkey` so global shortcuts work in the background without Accessibility permission.
   - If another utility (e.g. Spotlight, Raycast, Alfred) already owns the same combination, macOS rejects registration and DevPanel surfaces a clear toast warning. Changing global bindings takes effect after restarting DevPanel.
3. **Full Disk Access & Protected Folders**
   - File Explorer and Storage Analyzer skip TCC-protected folders (`Desktop`, `Documents`, `Downloads`, `Library/Safari`, etc.) gracefully and report the skipped count rather than crashing or hanging.
4. **Hosts File & System DNS Flush**
   - `/etc/hosts` is root-owned and `killall -HUP mDNSResponder` requires admin privileges. DevPanel intentionally never runs silent `sudo`; it provides a read-only viewer, preview generator, and non-privileged `dscacheutil -flushcache`.
5. **Clipboard Manager Password-Manager Detection**
   - Password-manager exclusion relies on the active frontmost app bundle ID (`NSWorkspace::frontmostApplication().bundleIdentifier()`) plus DevPanel's secret regexes. Unlisted third-party password apps can be added manually under Excluded Bundle IDs; disk persistence remains strictly opt-in (`false` by default).
6. **App Uninstaller Leftover Coverage**
   - Scans high-confidence user-scoped `~/Library/*` folders matching exact bundle IDs or unambiguous app names (≥ 4 chars). No uninstaller can guarantee discovering every arbitrary file created by an app; DevPanel intentionally errs on the side of safety rather than risking user documents or shared libraries.
7. **7z Archive Format**
   - ZIP, TAR, and TAR.GZ are built natively in pure Rust (`zip`, `tar`, `flate2`). `7z` requires an external `7z` CLI on `PATH`; DevPanel checks and reports availability honestly without bundling external binaries.
8. **File Explorer Drag & Drop / Inline Editing**
   - Copy/Cut/Paste, Move, Rename, Duplicate, New File/Folder, Multi-selection, Dual-pane browsing, Breadcrumbs, Editable path bar, List/Grid views, Quick Look, Open With, and Move to Trash are fully implemented. OS-level Finder drag-out / drag-in reordering inside `egui` tables is tracked as a future polish enhancement.

## External Environment & Release Limitations

- **Automated Screenshots**: `screencapture` is blocked in headless/unprivileged sessions without macOS **Screen Recording** TCC permission (`could not create image from display`). No screenshots are fabricated.
- **Signing & Notarization**: Local packaging uses ad-hoc signing (`-`); Developer ID signing and Apple notarization require Apple Developer credentials.
- **Intel Mac (`x86_64`)**: Build verified on Apple Silicon (`arm64`) macOS 27.3.1. Intel hardware runtime verification requires an `x86_64` Mac or CI runner.
- **Local Security CLIs**: `cargo-audit` and `cargo-deny` are configured in `.github/workflows/security.yml` and `deny.toml`, but are not installed locally in this workstation.
