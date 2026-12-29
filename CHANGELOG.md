# Changelog

All notable changes to DevPanel are documented in this file.

## [0.1.0] - 2026-12-29

### Added
- **Phase 1 — Core Project & Process Manager**: Cargo workspace (`devpanel-core`, `devpanel-ui`, `devpanel-mcp`), independent Tokio background runtime, bounded UI channels, versioned TOML config (`schema_version = 1`) with migrations, atomic writes, backups, corruption quarantine, and safe backup restore, `FeatureModule` trait & registry, native macOS folder picker, multi-stack detection (Java/Node/PHP/Rust/Docker Compose/custom TOML), SHA-256 command approval gating, `.env` secret masking & dynamic redaction, process-group supervision with macOS `libproc` PID-reuse protection, `vte` ANSI log parsing with plain-line fast-path & bounded log store, and custom action runner with Output Drawer.
- **Phase 2 — System Services, Dependencies & Ports**: Homebrew MySQL (`sh.brew.*` & `homebrew.mxcl.*`) and phpMyAdmin LaunchAgent detection & control, user-defined system services, TCP/HTTP readiness probes, dependency DAG ordering with cycle detection & failure blocking, native macOS `libproc` IPv4/IPv6/dual-stack port discovery, non-destructive port conflict resolution, and Docker daemon detection across Docker Desktop, OrbStack, and Colima.
- **Phase 3 — Setup from Terminal History & Workspace Discovery**: Explicitly opt-in, in-memory-only Zsh metafied/extended/multiline history parser, Bash & Terminal session history support, file-backed Verified/Uncertain classification, secret redaction, destructive/privileged command blocking, user-selected folder scanner, and review-first import.
- **Phase 4 — Productivity, Runtime Control & MCP**: Native macOS menu bar tray (`tray-icon`/`muda`), close-to-tray lifecycle, explicit Stop/Detach quit dialog, `Cmd+K` command palette with `↑`/`↓`/`Enter` navigation, project groups, named Start Profiles, merged chronological logs, tree-wide CPU/RSS telemetry, exponential-backoff crash recovery, Node.js/Java runtime manager detection & switching, opt-in LAN QR exposure with auto-restore, and `devpanel-mcp` server via `rmcp` exposing strictly 7 scoped tools over `0600` UDS with peer UID check plus optional localhost-only Streamable HTTP with bearer auth and Host/Origin validation.
- **Open-Source Excellence Upgrade**:
  - **Environment Health Doctor** (`Cmd+Shift+H`), plain-English **failure diagnosis** cards, and copyable secret-redacted diagnostics report.
  - **7-Step Interactive First-Run Onboarding Wizard** with native folder picker, stack preview, security approval step, and shortcuts tour.
  - **One-Click Config Backup Restore** with path-traversal protection and schema validation.
  - **Keyboard Shortcuts**: `Cmd+K`, `Cmd+O`, `Cmd+D`, `Cmd+L`, `Cmd+Shift+H`, `Cmd+R`, `Cmd+,`, `Cmd+Q`.
  - **Performance Benchmarks** (`examples/perf_bench.rs`) and ANSI plain-line fast path (>8M lines/sec).
  - **Curated Safe-by-Default Templates** (`templates/`, `examples/`) automatically validated in `cargo test`.
  - **CI/CD & Supply Chain**: Least-privilege GitHub Actions pinned to verified commit SHAs (`ci.yml`, `security.yml`, `release.yml` w/ CycloneDX SBOM & checksums), `dependabot.yml`, `deny.toml`, `CODEOWNERS`, issue/PR templates.
  - **Governance, Trust & Research**: `SECURITY.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SUPPORT.md`, `GOVERNANCE.md`, `docs/THREAT_MODEL.md`, `docs/PRIVACY.md`, `docs/SECURITY_ARCHITECTURE.md`, `docs/CROSS_PLATFORM_ROADMAP.md`, `docs/EXTENSION_ECOSYSTEM.md`, `docs/COMMUNITY_TEMPLATES.md`, `docs/COMMUNITY_ROADMAP.md`, `docs/GITHUB_SETTINGS.md`, `docs/PERFORMANCE.md`, `docs/OPEN_SOURCE_EXCELLENCE_ROADMAP.md`, `docs/research/*`, and Homebrew Cask draft template.
- **UI/UX Redesign (`devpanel-ui`)**:
  - Centralized design system (`design_system.rs`, `docs/DESIGN_SYSTEM.md`, `docs/UI_UX_AUDIT.md`, `docs/UI_IMPLEMENTATION_STATUS.md`) with spacing/radius/typography scales, 30+ vector icons, `AccessKit` widget metadata, icon+label status badges (never color-only), friendly empty/loading/error banners, and `"Copied!"` feedback.
  - Dynamic runtime loading of native macOS SF Pro (`SFNS.ttf`) and SF Mono (`SFNSMono.ttf`) with bundled fallback and live `System`/`Light`/`Dark` theme synchronization.
  - Streamlined 6-item navigation (`Overview`, `Projects`, `Services`, `Ports`, `Activity`, `Settings`) with `Cmd+1..6`, redesigned Overview dashboard, 8-section Settings with localhost MCP HTTP toggle, Pause/Follow log scrolling, and updated Command Palette & 7-step Onboarding Wizard.
- **Packaging & Docs**: Repeatable `scripts/package-macos.sh` producing signed `DevPanel.app` with valid `Info.plist`, generated `.icns`, entitlements, and bundled `devpanel-mcp`.
