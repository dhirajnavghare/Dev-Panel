# Cross-Platform Architecture & Roadmap

DevPanel's **initial release focus is macOS (Apple Silicon `arm64`)**. We do **not** claim Linux or Windows support today because those platforms do not yet have native implementations or test coverage.

## Current Separation of Concerns

| Layer | Portability | Notes |
|---|---|---|
| Config, migrations, validation, backups | Portable | Uses `directories`, `toml`, atomic file writes |
| Security (secrets, `.env`, approvals, cmd safety, path safety) | Portable | Pure Rust |
| Stack detectors, dependency DAG, readiness probes | Portable | Pure Rust + Tokio |
| History parser (Zsh metafication, Bash multiline) | Portable | Pure byte/UTF-8 parsing |
| LAN QR matrix generation | Portable | `qrcode` + `local-ip-address` |
| MCP server (`rmcp`) & HTTP security middleware | Portable | Needs Windows named-pipe transport if ported |
| Process identity & descendant walk (`process/platform.rs`) | macOS-specific | `libproc` (`PROC_PIDTBSDINFO`); `cfg(not(target_os = "macos"))` compile fallback only |
| Port discovery (`system/ports.rs`) | macOS-specific | `libproc` (`PROC_PIDLISTFDS`/`PROC_PIDFDSOCKETINFO`) |
| System services (`system/launchd.rs`) | macOS-specific | `launchctl` + Homebrew `sh.brew.*` / `homebrew.mxcl.*` |
| Packaging & signing (`scripts/package-macos.sh`) | macOS-specific | `.app`, `Info.plist`, `.icns`, `codesign` |

## Intel Mac (`x86_64-apple-darwin`) Status

- The codebase avoids ARM-only intrinsics and targets standard Apple Silicon + Intel macOS APIs.
- **Not yet verified on Intel Mac hardware**; adding a CI build target check is configured in `.github/workflows/release.yml` as optional/best-effort pending Intel runner availability.

## Future Linux Roadmap (Planned — Not Yet Implemented)
- Extract `PlatformBackend` trait inside `devpanel-core`.
- Implement `/proc/<pid>/stat` start-time PID-reuse guard & `/proc/<pid>/task` tree walk.
- Implement `/proc/net/tcp` + `/proc/net/tcp6` + `/proc/<pid>/fd` port discovery.
- Integrate `systemctl --user` for user-scoped services.
- Package AppImage / `.deb` / Flatpak + XDG paths.

## Future Windows Roadmap (Planned — Not Yet Implemented)
- Windows Job Objects for guaranteed orphan-process cleanup.
- `GetProcessTimes` creation-time PID-reuse guard.
- IP Helper API (`GetExtendedTcpTable`) port discovery.
- Named pipes with DACL user-SID checks replacing UDS for `devpanel-mcp`.
- MSI / winget packaging + AppData paths.
