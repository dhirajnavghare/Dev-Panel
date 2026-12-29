# DevPanel Product Roadmap

Last updated: 2026-12-29

## Delivered in v0.1.x (Current)
- **Core Process Manager**: Native folder onboarding, multi-stack detection (Java/Node/PHP/Rust/Docker Compose/TOML), SHA-256 command approval, `.env` masking & dynamic redaction, isolated process groups, `libproc` PID-reuse guard, orphan cleanup, ANSI logs, custom actions & Output Drawer.
- **System Services, DAG & Ports**: Homebrew (`sh.brew.*` / `homebrew.mxcl.*`) & LaunchAgent control, TCP/HTTP probes, DAG startup waves & failure blocking, native IPv4/IPv6/dual-stack port discovery, conflict resolution, Docker runtime detection.
- **Opt-In History & Discovery**: In-memory Zsh metafication/extended/multiline decoder, Bash & Terminal session support, Verified/Uncertain classification, secret redaction, destructive command blocking, folder scanning.
- **Productivity, Runtimes, LAN QR & MCP**: Menu bar status item, close-to-tray, explicit quit choices, `Cmd+K` palette, project groups, Start Profiles, merged logs, CPU/RSS metrics, crash recovery, Node/Java runtime switching, opt-in LAN QR with auto-restore, `devpanel-mcp` via `rmcp` (7 scoped tools over `0600` UDS & optional authenticated localhost HTTP).
- **Excellence Upgrade (this release cycle)**:
  - Health Doctor & actionable crash/failure diagnosis engine.
  - Interactive 7-step First-Run Onboarding Wizard.
  - Config backup restore & redacted diagnostics export.
  - Enhanced `Cmd+K` keyboard navigation (`↑`/`↓`/`Enter`) and macOS shortcuts.
  - ANSI fast-path performance optimization & benchmark suite.
  - Curated safe-by-default `templates/` and `examples/` with automated validation tests.
  - Hardened GitHub Actions CI/CD, Dependabot, release packaging, SBOM, `deny.toml`, governance & community templates.

## Near-Term (v0.2 — macOS Polish & Distribution)
- Apple Developer ID signing & automated `notarytool` notarization (once signing secrets are configured).
- Universal / dual-architecture macOS release matrix (`arm64` + verified `x86_64` Intel build).
- Official Homebrew Cask submission (requires notarized artifacts).
- Persistent per-service log rotation option (opt-in, secret-redacted).
- Richer failure diagnosis rules (Port collision auto-fix action button, missing `node_modules`/`vendor` hint, Maven/Gradle JVM mismatch hint).
- Accessibility audit pass (VoiceOver labels & high-contrast verification).

## Mid-Term (v0.3 — Team Workflows & Ecosystem)
- Declarative, review-gated repo manifest (`devpanel.toml`) for consistent teammate onboarding (every command still requires local approval).
- Export/import workspace bundles (excluding all secrets and raw `.env` values).
- Local reverse proxy / optional `.localhost` friendly URLs (non-privileged, zero `sudo` design research).
- Expanded curated template pack (Python uv/FastAPI/Django, Go air, Ruby on Rails, Elixir Phoenix).
- Interactive service dependency DAG visualization inside the UI.

## Long-Term (v1.0 — Cross-Platform Foundation)
- Formal `PlatformBackend` trait extraction inside `devpanel-core`.
- Linux backend (`systemd --user`, `/proc` start-time PID guard, `/proc/net/tcp*` port discovery, XDG paths).
- Windows backend (Job Objects for orphan cleanup, creation-time PID guard, IP Helper API, AppData paths).
- Community-governed template verification bot and signed template index.
