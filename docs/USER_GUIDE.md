# DevPanel User Guide

DevPanel lets you run, inspect, and coordinate local development environments on macOS without typing terminal commands.

## Getting Started

1. Launch **DevPanel.app**.
2. Click **+ Add Project Folder** and choose your project directory in the native macOS folder picker.
3. DevPanel automatically detects stacks (Maven, Gradle, Spring Boot, multi-module Java, Next.js, Vite, npm/pnpm/yarn/bun monorepos, PHP, Laravel, Queues, Horizon, Rust cargo/cargo-watch, Docker Compose v2, and custom TOML detectors).
4. Review each detected command and click **Approve Command** before starting it for the first time.
5. Click **Start** (or **Start All**) to launch services. Click **Open** to launch the service URL in your default browser, or **Logs** to inspect live ANSI-styled output.

## Navigation

DevPanel uses six focused primary views in the sidebar (with keyboard shortcuts `Cmd+1` through `Cmd+6`):

- **Overview (`Cmd+1`)**: At-a-glance status, running service counts, recommended next steps, recent projects, quick actions, and recent activity.
- **Projects (`Cmd+2`)**: Manage added projects (**My Projects**) or discover candidates from workspace folders and opt-in shell history (**Discover & History**).
- **Services (`Cmd+3`)**: View and control **Project Services**, **System & Docker**, and **Live Logs** (`Cmd+L`).
- **Ports (`Cmd+4`)**: Inspect native macOS IPv4/IPv6/dual-stack listeners, check port availability, and resolve conflicts safely.
- **Activity (`Cmd+5`)**: Review secret-redacted **Event History** and run **Health Doctor** (`Cmd+Shift+H`).
- **Settings (`Cmd+6` / `Cmd+,`)**: Organized into **General**, **Appearance** (`System` / `Light` / `Dark`), **Environment**, **Runtime Versions**, **Notifications**, **Security & Privacy**, **MCP Integration**, and **Advanced**.

## Key Workflows

### System Services & Docker
Open **Services → System & Docker** to inspect and control Homebrew MySQL (`sh.brew.mysql` / `homebrew.mxcl.mysql`), phpMyAdmin LaunchAgent (`local.phpmyadmin`), PostgreSQL/Redis agents, and user-defined system services, plus live Docker daemon health across Docker Desktop, OrbStack, and Colima.

### Ports & Conflict Resolution
Open **Ports** to inspect native macOS IPv4, IPv6, and dual-stack listeners, check port availability non-destructively, and resolve conflicts either by switching to a suggested free port or stopping a confirmed user-owned process.

### Opt-In Terminal History & Workspace Discovery
Open **Projects → Discover & History** to:
- Scan a workspace folder recursively for local projects, OR
- Explicitly consent to an **in-memory-only** scan of Zsh (`~/.zsh_history`), Bash (`~/.bash_history`), or Terminal session histories (`~/.zsh_sessions`).
Candidates are classified as **Verified** (on-disk markers confirmed) or **Uncertain**. Secrets are redacted and destructive/privileged commands are flagged **Blocked** and cannot be imported.

### Menu Bar, Window Closing & Quit Behavior
- Closing the main window (**red X**) hides DevPanel to the macOS menu bar while keeping all running services alive.
- Use the menu bar icon to show DevPanel or start/stop services quickly.
- Choosing **Quit DevPanel…** (or `Cmd+Q`) prompts whether to **Stop All & Quit**, **Detach & Keep Running** (re-attaches automatically on next launch using PID + start-time verification), or **Cancel**.

### Command Palette (`Cmd+K`)
Press `Cmd+K` anywhere (or click **Quick Search…** in the sidebar) to jump between views, launch **Fullstack** / **Backend Only** profiles, start/stop services, add projects, run Health Doctor, or refresh your login-shell environment and runtimes.

### Runtime Version Switching (Node.js & Java)
In any project header (under **Projects**), choose the desired Node.js or Java version discovered across `nvm`, `fnm`, Volta, `mise`, `asdf`, Homebrew, SDKMAN, and `/Library/Java/JavaVirtualMachines`. Visit **Settings → Runtime Versions** to view all installations or click **Rescan** after installing new versions.

### LAN QR Code Testing
Click the **LAN QR** icon button on any service with a port to explicitly confirm exposing it on `0.0.0.0`. Scan the rendered QR code from a phone on the same Wi-Fi network. Click **Restore Localhost** anytime — localhost binding is also restored automatically when the service stops.

### MCP Integration (AI Assistants)
Add `/Applications/DevPanel.app/Contents/MacOS/devpanel-mcp` as an MCP stdio server in your AI client (snippet available inside **Settings → MCP Integration**). Optional localhost Streamable HTTP mode can be toggled in **Settings → MCP Integration** or launched directly:

```bash
/Applications/DevPanel.app/Contents/MacOS/devpanel-mcp --http --port 39742
```

Send `Authorization: Bearer <token>` using the token shown in **Settings → MCP Integration**.
