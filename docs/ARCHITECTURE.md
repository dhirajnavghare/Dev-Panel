# DevPanel Architecture

## Overview

DevPanel is a native macOS desktop application written in Rust for managing local development projects, background services, system infrastructure, and recurring developer workflows without requiring users to type terminal commands.

The workspace is split into three focused crates:

```text
Dev-Panel/
├── crates/
│   ├── devpanel-core/   # Headless engine: config, detection, supervision, probes, ports, history, runtimes, LAN, IPC, modules
│   ├── devpanel-ui/     # Native macOS GUI (eframe/egui 0.34, rfd, tray-icon, muda)
│   └── devpanel-mcp/    # Scoped MCP server (official rmcp crate) communicating over local UDS
├── docs/                # Architecture, configuration, security, extending, user guide, build/release, status
├── scripts/             # Build, icon generation, packaging, and signing scripts
└── assets/              # Info.plist template, entitlements, generated icon assets
```

## Core Design Principles

1. **Headless Core (`devpanel-core`)**: All business logic, lifecycle orchestration, config management, security enforcement, and macOS integrations live in `devpanel-core` with zero GUI dependencies.
2. **Independent Tokio Runtime**: `devpanel-core::runtime::DevPanelEngine` owns a dedicated Tokio runtime on a background thread. The UI communicates exclusively through bounded channels (`mpsc` command channel and bounded snapshot/event channel) so the GUI stays responsive under heavy log throughput.
3. **Explicit Security Boundaries**:
   - Repository-derived commands carry a SHA-256 fingerprint (`command + argv + cwd + source`). Execution is refused until the user explicitly approves that exact fingerprint.
   - `.env` secrets are parsed, masked in UI views, and dynamically scrubbed from logs, audit events, and IPC/MCP responses before storage or transmission.
   - Process control verifies `(pid, pbi_start_tvsec, pbi_start_tvusec, uid)` via macOS `libproc` before signaling any process or process group, preventing PID-reuse mistakes and cross-user termination.
   - No automatic `sudo`, no automatic LAN exposure, no raw shell history persistence, and no arbitrary shell execution over MCP.
4. **TOML-Driven Extensibility & Static Feature Modules**:
   - Users extend DevPanel through versioned (`schema_version = 1`) TOML files: `detectors.toml`, `services.toml`, and `actions.toml`.
   - Internal subsystems implement the `FeatureModule` trait and register inside the central `ModuleRegistry`.
5. **Local UDS IPC & Scoped MCP**:
   - `devpanel-core` serves a typed JSON-lines protocol on a `0600` Unix Domain Socket inside a `0700` directory with peer UID verification.
   - `devpanel-mcp` uses the official `rmcp` crate and exposes only 7 strictly scoped tools (`list_projects`, `list_services`, `get_service_status`, `start_service`, `stop_service`, `restart_service`, `read_logs`) over stdio or optional localhost-only Streamable HTTP protected by per-install bearer auth plus `Host`/`Origin` validation.

## Key Technical Decisions

| Decision | Choice | Rationale |
|---|---|---|
| GUI Framework | `eframe`/`egui` 0.34 | Matches installed Rust 1.92 MSRV, native Metal rendering via `wgpu`, zero webview bloat, crisp Retina scaling, fast compile & tight control over log spans and command palette. |
| Native macOS Dialogs | `rfd` 0.18 | Native `NSOpenPanel` folder picker without custom Objective-C boilerplate. |
| Menu Bar Status Item | `tray-icon` 0.29 + `muda` 0.22 | Native macOS `NSStatusItem` & menu integration running on the main event loop thread. |
| macOS Process & Port Introspection | `libproc` 0.15 + `libc` + `sysinfo` 0.38 | Native `PROC_PIDTBSDINFO` start-time PID-reuse guard, `PROC_PIDLISTFDS`/`PROC_PIDFDSOCKETINFO` port discovery without shelling out to `lsof` for user-owned processes, and tree-wide CPU/RSS metrics. |
| Homebrew Service Detection | `sh.brew.*` AND `homebrew.mxcl.*` | Verified on macOS 27.3.1 where Homebrew installs `sh.brew.mysql.plist` alongside legacy `homebrew.mxcl.*.plist` agents. |
| ANSI Parsing | `vte` 0.15 | State-machine VT/ANSI parser producing structured `StyledSpan` records with fg/bg/style attributes. |
| MCP Server | `rmcp` 3.17 + `axum` 0.8 | Official Model Context Protocol Rust SDK supporting stdio and Streamable HTTP transports. |
| Config Format & Safety | TOML (`schema_version = 1`) + atomic writes + backups | Human-readable, diffable, validated with versioned migrations and corruption quarantine backups. |
| Runtime State | `state.json` (in Application Support) | Tracks active managed service leases `(pid, pgid, start_sec, start_usec, lan_restore)` for safe relaunch re-attach, orphan cleanup, and automatic localhost restoration. |

## Data & Control Flow

```text
[devpanel-ui (Main Thread)]
   |-- bounded mpsc::Sender<EngineCommand> --> [DevPanelEngine (Tokio Thread)]
   |<-- bounded mpsc::Receiver<EngineEvent> --     |-- ConfigStore (TOML + migrations + backups)
                                                   |-- ModuleRegistry (FeatureModule impls)
[devpanel-mcp (stdio or 127.0.0.1 HTTP)]           |-- StackDetector + CustomActions
   |-- UDS 0600 + peer UID check ----------------> |-- ProcessSupervisor (PGID + libproc guard)
                                                   |-- LogStore (ANSI vte + secret redaction)
                                                   |-- SystemServices (launchd, probes, DAG, ports, Docker)
                                                   |-- HistoryScanner (in-memory only, opt-in)
                                                   |-- RuntimeManager (Node/Java PATH & JAVA_HOME)
                                                   |-- LanManager (opt-in bind + QR + auto-restore)
```

## Configuration Locations

- Override: `DEVPANEL_CONFIG_DIR` (redirects both config and data directories for isolation & testing).
- Default Config: `~/.config/devpanel/` (`config.toml`, `projects.toml`, `profiles.toml`, `workspaces.toml`, `env_overrides.toml`, `detectors.toml`, `services.toml`, `actions.toml`, `mcp_token`).
- Default Data/State: `~/Library/Application Support/DevPanel/` (`state.json`, `backups/`, `audit.log`, `devpanel.sock`, optional `clipboard_history.json` only when opted in).

## Unified Productivity & System Modules

Added cleanly without rewriting existing Phases 1–4 modules:

- **Core (`devpanel-core`)**: `fuzzy.rs`, `macos_native.rs` (`NSFileManager` Trash, `NSWorkspace` frontmost app, safe zero-shell `open`/`qlmanage`), `permissions.rs`, `shortcuts.rs`, `files.rs`, `clipboard.rs`, `apps.rs`, `processes.rs`, `env_manager.rs`, `workspaces.rs`, `storage.rs`, `file_utils.rs`, `system_utils.rs`.
- **UI (`devpanel-ui`)**: `hotkeys.rs` (`global-hotkey` Carbon background shortcuts + `arboard` watcher), `views_files.rs`, `views_productivity.rs` (Quick Launcher, Clipboard, Apps, Workspaces), `views_monitor.rs` (Processes, Environment, Storage w/ treemap), `views_utilities.rs` (File & System/Network Utilities), plus Settings → `Shortcuts` and `Permissions` and Ports quick filter chips (`3000..9000`).
- **Concurrency**: Heavy operations (directory recursive search, folder size calculation, app bundle discovery/sizing, storage analysis) execute off the UI thread using `std::thread::spawn` + `mpsc::channel` + `Arc<AtomicBool>` cancellation tokens, keeping the `eframe`/`egui` render loop responsive.
