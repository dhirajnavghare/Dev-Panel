# Changelog

All notable changes to DevPanel are documented in this file.

## [0.1.0] - 2026-12-29

### Added
- **Phase 1 — Core Project & Process Manager**: Cargo workspace (`devpanel-core`, `devpanel-ui`, `devpanel-mcp`), independent Tokio background runtime, bounded UI channels, versioned TOML config (`schema_version = 1`) with migrations, backups, and corruption recovery, `FeatureModule` trait & registry, native macOS folder picker, multi-stack detection (Java/Node/PHP/Rust/Docker Compose/custom TOML), SHA-256 command approval gating, `.env` secret masking & dynamic redaction, process-group supervision with macOS `libproc` PID-reuse protection, `vte` ANSI log parsing & bounded log store, and custom action runner with Output Drawer.
- **Phase 2 — System Services, Dependencies & Ports**: Homebrew MySQL (`sh.brew.*` & `homebrew.mxcl.*`) and phpMyAdmin LaunchAgent detection & control, user-defined system services, TCP/HTTP readiness probes, dependency DAG ordering with cycle detection & failure blocking, native macOS `libproc` IPv4/IPv6/dual-stack port discovery, non-destructive port conflict resolution, and Docker daemon detection across Docker Desktop, OrbStack, and Colima.
- **Phase 3 — Setup from Terminal History & Workspace Discovery**: Explicitly opt-in, in-memory-only Zsh metafied/extended/multiline history parser, Bash & Terminal session history support, file-backed Verified/Uncertain classification, secret redaction, destructive/privileged command blocking, user-selected folder scanner, and review-first import.
- **Phase 4 — Productivity, Runtime Control & MCP**: Native macOS menu bar tray (`tray-icon`/`muda`), close-to-tray lifecycle, explicit Stop/Detach quit dialog, `Cmd+K` command palette, project groups, named Start Profiles, merged chronological logs, tree-wide CPU/RSS telemetry, exponential-backoff crash recovery, Node.js/Java runtime manager detection & switching, opt-in LAN QR exposure with auto-restore, and `devpanel-mcp` server via `rmcp` exposing strictly 7 scoped tools over `0600` UDS with peer UID check plus optional localhost-only Streamable HTTP with bearer auth and Host/Origin validation.
- **Packaging & Docs**: Repeatable `scripts/package-macos.sh` producing signed `DevPanel.app` with valid `Info.plist`, generated `.icns`, entitlements, and bundled `devpanel-mcp`. Complete documentation suite.
