# DevPanel

**A beautiful, reliable, secure, open-source macOS control center for local development environments.**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Platform: macOS](https://img.shields.io/badge/Platform-macOS%2013%2B%20(Apple%20Silicon)-black.svg)](docs/CROSS_PLATFORM_ROADMAP.md)
[![Rust](https://img.shields.io/badge/Built%20with-Rust%201.92%2B-orange.svg)](Cargo.toml)
[![CI](https://github.com/dhirajnavghare/Dev-Panel/actions/workflows/ci.yml/badge.svg)](https://github.com/dhirajnavghare/Dev-Panel/actions/workflows/ci.yml)

DevPanel gives developers a native, fast, local-first control center for running projects, databases, background workers, ports, runtimes, and AI agent MCP integrations — without memorizing terminal commands, paying annual subscriptions, or burning RAM on heavy webview wrappers.

---

## Why DevPanel?

- **Local-First & Zero Telemetry**: No cloud account, no analytics, no sync servers. All configuration stays in `0700`/`0600` local files.
- **Safe by Default**: Repository-detected, template, and history-imported commands **never run automatically** — each is SHA-256 fingerprinted and requires explicit review and approval. No automatic `sudo`. No default LAN exposure.
- **Fast Native Rust Core**: Powered by an independent Tokio runtime, Metal-accelerated `eframe`/`egui` UI, and native macOS `libproc` introspection (~1.5 ms port scans, >900k redacted log lines/sec).
- **Transparent Diagnostics**: Built-in **Health Doctor** (`Cmd+Shift+H`) and plain-English **failure diagnosis** for port conflicts, stopped Docker daemons, missing `PATH`/`JAVA_HOME`, or missing dependencies.
- **AI-Agent Ready (Safely)**: Ships `devpanel-mcp` built on the official `rmcp` crate exposing strictly **7 scoped tools** over a `0600` Unix socket (zero arbitrary shell execution).

---

## Key Features

- **Project & Process Manager**: Native macOS folder picker, automatic detection for **Java** (Maven, Gradle, Spring Boot, multi-module), **Node.js** (Next.js, Vite, npm, pnpm, yarn, bun, monorepos), **PHP** (built-in server, Laravel, Queues, Horizon, Vite), **Rust** (`cargo run`, `cargo watch`), **Docker Compose v2**, and custom TOML detectors.
- **Process Supervision & Logs**: Isolated process groups, macOS `libproc` start-time PID-reuse protection, orphan descendant cleanup, graceful shutdown escalation, crash recovery with exponential backoff, masked `.env` secrets, ANSI-colored bounded logs, search/regex/filters, merged chronological logs, tree-wide CPU & RSS monitoring, and custom actions with a live Output Drawer.
- **System Services, DAG & Ports**: Homebrew MySQL (`sh.brew.*` & `homebrew.mxcl.*`) and phpMyAdmin LaunchAgent integration, user-defined system services, TCP/HTTP readiness probes, dependency DAG startup waves & failure blocking, native IPv4/IPv6/dual-stack port discovery, non-destructive conflict resolution, and Docker daemon detection across **Docker Desktop**, **OrbStack**, and **Colima**.
- **Opt-In History & Workspace Discovery**: Strictly opt-in, in-memory-only Zsh (metafication decoding, extended timestamps, multiline continuations), Bash, and Terminal session history scanning with Verified/Uncertain classification, secret redaction, destructive command blocking, and folder scanning.
- **Productivity & macOS Integration**: Native menu bar status item, close-to-tray lifecycle, Stop/Detach quit dialog, 7-step First-Run Onboarding Wizard, keyboard-first `Cmd+K` Command Palette (`↑`/`↓`/`Enter`), project groups, Start Profiles (`Fullstack`, `Backend Only`), per-project Node.js & Java switching (`nvm`, `fnm`, `Volta`, `mise`, `asdf`, Homebrew, SDKMAN), and opt-in LAN QR code preview with automatic localhost restoration.
- **Config Safety**: `schema_version = 1` TOML configs with atomic writes, versioned migrations, corruption quarantine, and one-click backup restore.

---

## Quick Start

### Download Prebuilt macOS App (Free Direct Distribution)
- **Apple Silicon (M1–M4, macOS 13+):** [DevPanel-macos-arm64.dmg](https://github.com/dhirajnavghare/Dev-Panel/releases/latest/download/DevPanel-macos-arm64.dmg)
- **Intel Mac (`x86_64`, macOS 13+):** [DevPanel-macos-x86_64.dmg](https://github.com/dhirajnavghare/Dev-Panel/releases/latest/download/DevPanel-macos-x86_64.dmg)

See [docs/FREE_DISTRIBUTION_AND_UPDATES.md](docs/FREE_DISTRIBUTION_AND_UPDATES.md) for ad-hoc Gatekeeper opening instructions (**System Settings → Privacy & Security → Open Anyway**) and signed automatic updates.

### Build & Run from Source
```bash
git clone https://github.com/dhirajnavghare/Dev-Panel.git
cd Dev-Panel

# Launch in development (uses ~/.config/devpanel/ or set DEVPANEL_CONFIG_DIR)
cargo run -p devpanel-ui
```

### Package `DevPanel.app`
```bash
./scripts/package-macos.sh
open dist/DevPanel.app
```

For signed builds, `/Applications` installation, and Homebrew Cask notes, see [docs/BUILD_AND_RELEASE.md](docs/BUILD_AND_RELEASE.md).

---

## MCP Integration (AI Assistants)

Connect Claude Desktop, Cursor, or any MCP-compatible client to the bundled `devpanel-mcp` binary ([examples/mcp-claude-desktop.json](examples/mcp-claude-desktop.json)):

```json
{
  "mcpServers": {
    "devpanel": {
      "command": "/Applications/DevPanel.app/Contents/MacOS/devpanel-mcp",
      "args": []
    }
  }
}
```

Exposed tools (strict allowlist): `list_projects`, `list_services`, `get_service_status`, `start_service`, `stop_service`, `restart_service`, `read_logs`. Optional localhost-only Streamable HTTP mode requires a per-install 256-bit Bearer token and enforces `Host`/`Origin` DNS rebinding protection.

---

## Architecture

```text
Dev-Panel/
├── crates/
│   ├── devpanel-core/   # Headless engine: config, security, doctor, detectors, supervision, ports, history, runtimes, LAN, IPC
│   ├── devpanel-ui/     # Native macOS GUI (eframe/egui, rfd, tray-icon, muda)
│   └── devpanel-mcp/    # Scoped MCP server (official rmcp crate)
├── templates/           # Curated, CI-validated safe-by-default TOML templates
├── examples/            # Copy-pasteable config & MCP client examples
├── packaging/           # Homebrew Cask draft template
├── scripts/             # Icon generation & macOS .app packaging/signing
└── docs/                # Architecture, security, research, guides, roadmap, performance
```

---

## Security & Privacy

- [Security Policy & Vulnerability Reporting](SECURITY.md)
- [Security Architecture](docs/SECURITY_ARCHITECTURE.md)
- [STRIDE Threat Model](docs/THREAT_MODEL.md)
- [Privacy Policy](docs/PRIVACY.md)

---

## Documentation

| Topic | Link |
|---|---|
| User Guide | [docs/USER_GUIDE.md](docs/USER_GUIDE.md) |
| Configuration Reference | [docs/CONFIGURATION.md](docs/CONFIGURATION.md) |
| Architecture | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) |
| Extending DevPanel | [docs/EXTENDING.md](docs/EXTENDING.md) |
| Community Templates | [docs/COMMUNITY_TEMPLATES.md](docs/COMMUNITY_TEMPLATES.md) |
| Performance Baselines | [docs/PERFORMANCE.md](docs/PERFORMANCE.md) |
| Cross-Platform Roadmap | [docs/CROSS_PLATFORM_ROADMAP.md](docs/CROSS_PLATFORM_ROADMAP.md) |
| Product Roadmap | [docs/research/PRODUCT_ROADMAP.md](docs/research/PRODUCT_ROADMAP.md) |
| Competitive Analysis | [docs/research/COMPETITIVE_ANALYSIS.md](docs/research/COMPETITIVE_ANALYSIS.md) |
| Build & Release | [docs/BUILD_AND_RELEASE.md](docs/BUILD_AND_RELEASE.md) |

---

## Contributing & Community

Contributions of code, templates, docs, and bug reports are warmly welcome!
Read [CONTRIBUTING.md](CONTRIBUTING.md), [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md), [SUPPORT.md](SUPPORT.md), and [GOVERNANCE.md](GOVERNANCE.md).

## License

MIT — see [LICENSE](LICENSE).
