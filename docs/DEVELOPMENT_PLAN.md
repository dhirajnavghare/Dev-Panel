# DevPanel Development Plan — macOS Productivity & Developer Control Center

This plan guides the incremental enhancement of the existing **DevPanel** Rust (`eframe`/`egui` + Tokio `devpanel-core` + `devpanel-mcp`) application into a unified macOS productivity and developer control center without rewriting or breaking existing functionality.

## Existing Baseline (Preserved 100%)

- Workspace crates: `devpanel-core` (headless Tokio engine), `devpanel-mcp` (7-tool scoped MCP server), `devpanel-ui` (`eframe 0.34` / `egui 0.34` with SF Pro / SF Mono design system and `tray-icon` menu bar).
- Already implemented and verified (27/27 tests): TOML config (`schema_version = 1`) with atomic writes/backups/migrations, SHA-256 command approval gating, `.env` masking & secret redaction, process-group supervision w/ `libproc` PID-reuse guard, ANSI log store, stack detection (Java/Node/PHP/Rust/Docker), Homebrew & LaunchAgent control, DAG dependencies, native macOS `libproc` port discovery, Docker daemon detection, opt-in shell history discovery, runtime version control (`nvm`/`fnm`/`Volta`/`mise`/`asdf`/`Homebrew`/`SDKMAN`), LAN QR exposure, Health Doctor, 7-step onboarding wizard, and signed `dist/DevPanel.app`.

## Minimal Dependency Additions

| Crate | Purpose | Notes |
| :--- | :--- | :--- |
| `md-5 = "0.10"` | Legacy MD5 checksums | Aligns with existing `sha2 = "0.10"` |
| `flate2 = "1.2"` | GZIP compression/decompression | Already in `Cargo.lock` |
| `tar = "0.4"` | TAR archive read/write | Pure Rust, MSRV 1.65 |
| `zip = "9.10"` (`deflate` only) | ZIP archive read/write | Pure Rust, Zip-Slip hardened |
| `walkdir = "3.1"` | Safe non-symlink-looping traversal | MSRV 1.85 |
| `arboard = "3.7"` | Native macOS `NSPasteboard` access | Already in `Cargo.lock` |
| `global-hotkey = "0.11"` | Background global hotkeys (Carbon) | Works without Accessibility permission |
| `objc2-foundation = "0.3"` / `objc2-app-kit = "0.3"` | Native `NSFileManager` Trash & `NSWorkspace` frontmost app | Already in `Cargo.lock` (zero extra crates) |

## macOS Permissions & Restrictions Matrix

| Capability | Permission / Restriction | Safe DevPanel Behavior |
| :--- | :--- | :--- |
| Global hotkeys (`Option+Space`, `Option+Shift+Space`) | Carbon `RegisterEventHotKey` | Works in background without Accessibility; conflict errors reported clearly |
| Move to Trash | `NSFileManager::trashItemAtURL` | Native Trash with Put Back; falls back to unique `~/.Trash` rename if needed |
| Clipboard history | `NSPasteboard` + frontmost bundle check | In-memory by default; disk persistence strictly opt-in; excludes password managers |
| Process termination | Same-UID only (`euid`) | Verifies PID + start-time; refuses protected/system/other-user PIDs without sudo |
| File Explorer / Storage Analyzer | TCC for Desktop/Documents/Downloads/FDA | Skips inaccessible directories gracefully; never loops on symlinks |
| Hosts file edit | Root-owned `/etc/hosts` | Read-only viewer + diff preview + backup generator; never runs silent `sudo` |
| DNS flush | User cache via `dscacheutil -flushcache` | Explains that `mDNSResponder` restart requires admin |
| Window position restoration | Accessibility permission | Clearly separates app launching from window positioning |
| Certificates & SSH keys | Read-only public metadata | Never reads, displays, logs, or uploads private keys |

## Phased Execution Order

1. **Phase 0 — Audit & Plan** (this document, baseline verified).
2. **Phase 1 — Shared Core Infrastructure** (`fuzzy.rs`, `macos_native.rs`, `permissions.rs`, `shortcuts.rs`, backward-compatible config models for favorites/recent dirs/clipboard/workspaces/shortcuts/env overrides).
3. **Phase 2 — File Explorer** (`files/mod.rs`: tabs, dual-pane, breadcrumbs, path bar, list/grid, copy/cut/paste/rename/duplicate/move/create/trash, multi-select, sort, filters, copy path modes, Open With, Quick Look, folder size, metadata/permissions/symlinks).
4. **Phase 3 — Global Quick Launcher** (fuzzy ranked search across apps, files, folders, projects, recents, favorites, clipboard, processes, DevPanel commands; background `Option+Space` hotkey).
5. **Phase 4 — Clipboard Manager** (`clipboard.rs`: in-memory by default, opt-in persistence, search, pin, snippets, categories, TTL, password-manager exclusion, `Option+Shift+Space` hotkey).
6. **Phase 5 — Application Manager** (`apps.rs`: discover `.app` bundles, parse `Info.plist`, metadata, extensions, lazy size, launch, safe preview-confirmed Trash uninstaller).
7. **Phase 6 — Process & Port Manager** (`processes.rs` via `sysinfo` + `libproc` PID-reuse guard; quick port filter chips `3000..9000` in Ports view).
8. **Phase 7 — Development Environment Manager** (`env_manager.rs`: Java/Node/PHP/Rust/Git/Docker audit, conflict detection, PATH inspector, DevPanel env overrides + shell diff preview & backup, project env compare).
9. **Phase 8 — Project & Service Manager Integration** (favorites, recents, multi-module Java indicator, open in IDE/Terminal, quick links from Dashboard & Explorer).
10. **Phase 9 — Workspace Manager** (`workspaces.rs`: saved profiles, Java Backend/Frontend/Full Stack templates, multi-app/dir/URL/profile launcher, explicit app-launch vs window-layout distinction).
11. **Phase 10 — Storage Analyzer** (`storage.rs`: cancellable incremental scan, tree, squarified treemap, large files, duplicates, empty dirs, dev cleanup categories, Trash-first confirmed cleanup).
12. **Phase 11 — File Utilities** (`file_utils.rs`: text diff, binary compare, directory compare, SHA-256/512/MD5, batch rename w/ preview, ZIP/TAR/TAR.GZ w/ Zip-Slip defense, folder sync dry-run, MIME/metadata).
13. **Phase 12 — System & Network Utilities** (`system_utils.rs`: interfaces, local IP, opt-in public IP, DNS viewer/flush, connectivity check, hosts viewer/diff/backup, cert inspector, SSH alias/pubkey manager, disks/memory/uptime/battery/login items).
14. **Phase 13 — Unified UI Integration, Security Review, Benchmarks, Packaging & Verification**.
