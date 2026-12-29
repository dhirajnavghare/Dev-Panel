# DevPanel Security Review

This document summarizes the security audit conducted after adding the macOS productivity and developer control center modules (File Explorer, Quick Launcher, Clipboard Manager, Application Manager, Process Manager, Environment Manager, Workspace Manager, Storage Analyzer, File Utilities, System/Network Utilities, Shortcuts, and Permissions).

## Verified Security Controls

| Control Area | Implementation | Status |
| :--- | :--- | :--- |
| Zero arbitrary shell execution | All OS launches (`open`, `open -R`, `open -a`, `qlmanage`, `dscacheutil`, `scutil`, `pmset`, `openssl x509`, `curl` on-demand IP) pass strict argv arrays via `std::process::Command` with zero `/bin/sh -c` interpolation. | Verified |
| Path traversal & Zip Slip defense | `files::validate_entry_name` rejects `/`, `\`, `.`, `..`, and `\0`; `file_utils::safe_archive_rel_path` blocks absolute paths and `..` in both ZIP and TAR.GZ extraction; `config::restore_backup` uses `resolve_within_root`. | Verified (unit tested) |
| Safe Trash-first deletion | `macos_native::move_to_trash` uses native `NSFileManager::trashItemAtURL` with `~/.Trash` collision-safe fallback. Zero silent `rm -rf`. | Verified |
| Safe App Uninstaller | Scans strictly user-scoped `~/Library/{Application Support,Preferences,Caches,Logs,Saved Application State,HTTPStorages,WebKit,Containers}` matching exact bundle ID (≥ 6 chars w/ `.`) or exact app name (≥ 4 chars, blocking generic names like `App`/`Code`). Never touches `~/Documents`, `~/Desktop`, `/System`, or shared Frameworks; always previews & confirms; refuses system apps. | Verified (unit tested) |
| Clipboard Privacy | **In-memory only by default** (`persist_to_disk_opted_in = false`). Skips known password managers (`1Password`, `Bitwarden`, `KeePassXC`, `Keychain Access`, `Dashlane`, `LastPass`, `Enpass`, `NordPass`) via `NSWorkspace::frontmostApplication().bundleIdentifier()` and skips strings matching DevPanel's secret regex patterns (`SecretPatterns`). Optional persistence uses `0600`. | Verified (unit tested) |
| Process Ownership & PID-Reuse Guard | `processes::terminate_process_verified` requires explicit confirmation, blocks PID 0/1/self and protected macOS daemons, checks current-user UID, and verifies PID+start-time before sending `SIGTERM`/`SIGKILL`. | Verified |
| Env & Dotfile Safety | User env overrides stored separately (`0600` `env_overrides.toml`). Exporting to `~/.zshrc` requires preview + explicit confirmation and writes a timestamped backup first. Project env comparison masks secret keys. | Verified (unit tested) |
| Private Key Protection | `system_utils::inspect_certificate_file` refuses files containing `PRIVATE KEY`. SSH helper reads `~/.ssh/config` aliases and `*.pub` filenames only; never reads or uploads private keys. | Verified (unit tested) |
| Hosts & DNS Least Privilege | Never runs silent `sudo`. `/etc/hosts` offers read-only parsing + diff preview generator. DNS flush uses non-privileged `dscacheutil -flushcache` and notes when admin `mDNSResponder` restart is needed. | Verified (unit tested) |
| On-Demand Network Only | Public IP lookup (`api.ipify.org`) runs strictly when the user clicks the button; zero background telemetry or phone-home traffic. | Verified |
| Existing DevPanel Boundaries Preserved | SHA-256 repo command approval, `.env` masking, `0600` UDS IPC w/ peer UID check, 7-tool `devpanel-mcp`, opt-in LAN QR w/ auto-restore, opt-in in-memory shell history. | Verified (integration tested) |

## Remaining Honest Boundaries

- `cargo-audit` / `cargo-deny` are not installed in this local environment; CI workflows (`security.yml`) run dependency and license audits automatically on GitHub Actions.
- App Sandbox is intentionally disabled because DevPanel spawns user-approved developer toolchains (`node`, `java`, `php`, `cargo`, `docker`).
- `DEVPANEL_CONFIG_DIR` and `0600` files protect against other local users, not root or processes already running as the same macOS UID.
