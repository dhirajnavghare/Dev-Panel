# DevPanel

A production-quality, native macOS desktop application in Rust for managing local development projects, background services, system infrastructure, and recurring developer workflows — without typing terminal commands.

## Features

- **Project & Process Manager (Phase 1)**: Native macOS folder onboarding, automatic stack detection (Java Maven/Gradle/Spring Boot/multi-module, Node.js Next.js/Vite/npm/pnpm/yarn/bun/monorepos, PHP/Laravel/Queues/Horizon, Rust `cargo`/`cargo watch`, Docker Compose v2, custom TOML detectors), SHA-256 command approval gating, masked `.env` secrets, isolated process-group supervision with macOS `libproc` PID-reuse protection, graceful shutdown escalation, ANSI-styled bounded logs, and custom actions with a live Output Drawer.
- **System Services, Dependencies & Ports (Phase 2)**: Homebrew MySQL (`sh.brew.*` & `homebrew.mxcl.*`) and phpMyAdmin LaunchAgent integration, user-defined system services, TCP/HTTP readiness probes, dependency DAG startup waves with cycle detection and failure propagation, native macOS IPv4/IPv6/dual-stack port discovery, non-destructive conflict resolution, and Docker daemon detection across Docker Desktop, OrbStack, and Colima.
- **Opt-In History & Workspace Discovery (Phase 3)**: Strictly opt-in, in-memory-only Zsh (metafication decoding, extended timestamps, multiline continuations), Bash, and Terminal session history scanning; file-backed **Verified** / **Uncertain** classification; comprehensive secret redaction; destructive/privileged command blocking; and recursive folder scanning.
- **Productivity, Runtimes, LAN QR & MCP (Phase 4)**: Native macOS menu bar status item, close-to-tray lifecycle, explicit Stop/Detach quit choices, `Cmd+K` command palette, project groups, named Start Profiles (Fullstack & Backend Only), merged chronological logs, tree-wide CPU & RSS metrics, exponential-backoff crash recovery, per-project Node.js & Java version resolution (`nvm`, `fnm`, Volta, `mise`, `asdf`, Homebrew, SDKMAN), opt-in LAN QR exposure with automatic localhost restoration, and scoped `devpanel-mcp` server built on the official `rmcp` crate over `0600` UDS (or optional localhost-only Streamable HTTP with bearer auth and DNS rebinding protection).

## Quick Start

```bash
# Run tests
cargo test --workspace

# Launch DevPanel in development
cargo run -p devpanel-ui

# Build & sign distributable DevPanel.app
./scripts/package-macos.sh
open dist/DevPanel.app
```

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [User Guide](docs/USER_GUIDE.md)
- [Configuration](docs/CONFIGURATION.md)
- [Security](docs/SECURITY.md)
- [Extending DevPanel](docs/EXTENDING.md)
- [Build & Release](docs/BUILD_AND_RELEASE.md)
- [Implementation Status](docs/IMPLEMENTATION_STATUS.md)
- [Changelog](CHANGELOG.md)

## License

MIT — see [LICENSE](LICENSE).
