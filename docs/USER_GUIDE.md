# DevPanel User Guide

DevPanel lets you run, inspect, and coordinate local development environments on macOS without typing terminal commands.

## Getting Started

1. Launch **DevPanel.app**.
2. Click **+ Add Project Folder** and choose your project directory in the native macOS folder picker.
3. DevPanel automatically detects stacks (Maven, Gradle, Spring Boot, multi-module Java, Next.js, Vite, npm/pnpm/yarn/bun monorepos, PHP, Laravel, Queues, Horizon, Rust cargo/cargo-watch, Docker Compose v2, and custom TOML detectors).
4. Review each detected command and click **Approve Command** before starting it for the first time.
5. Click **Start** (or **Start All**) to launch services. Click **Open** to launch the service URL in your default browser, or **Logs** to inspect live ANSI-styled output.

## Key Workflows

### System Services & Docker
Open **System Services** in the sidebar to inspect and control Homebrew MySQL (`sh.brew.mysql` / `homebrew.mxcl.mysql`), phpMyAdmin LaunchAgent (`local.phpmyadmin`), PostgreSQL/Redis agents, and user-defined system services, plus live Docker daemon health across Docker Desktop, OrbStack, and Colima.

### Ports & Conflict Resolution
Open **Ports & Conflicts** to inspect native macOS IPv4, IPv6, and dual-stack listeners, check port availability non-destructively, and resolve conflicts either by switching to a suggested free port or stopping a confirmed user-owned process.

### Opt-In Terminal History & Workspace Discovery
Open **History Discovery** to:
- Scan a workspace folder recursively for local projects, OR
- Explicitly consent to an **in-memory-only** scan of Zsh (`~/.zsh_history`), Bash (`~/.bash_history`), or Terminal session histories (`~/.zsh_sessions`).
Candidates are classified as **Verified** (on-disk markers confirmed) or **Uncertain**. Secrets are redacted and destructive/privileged commands are flagged **BLOCKED** and cannot be imported.

### Menu Bar, Window Closing & Quit Behavior
- Closing the main window (**red X**) hides DevPanel to the macOS menu bar while keeping all running services alive.
- Use the menu bar icon to show DevPanel or start/stop services quickly.
- Choosing **Quit DevPanel…** (or `Cmd+Q`) prompts whether to **Stop All & Quit**, **Detach & Keep Running** (re-attaches automatically on next launch using PID + start-time verification), or **Cancel**.

### Command Palette (`Cmd+K`)
Press `Cmd+K` anywhere to jump between views, launch **Fullstack** / **Backend Only** profiles, start/stop services, add projects, or refresh your login-shell environment and runtimes.

### Runtime Version Switching (Node.js & Java)
In any project header, choose the desired Node.js or Java version discovered across `nvm`, `fnm`, Volta, `mise`, `asdf`, Homebrew, SDKMAN, and `/Library/Java/JavaVirtualMachines`. Click **↻ Refresh Env** after installing new versions.

### LAN QR Code Testing
Click **LAN QR** on any service with a port to explicitly confirm exposing it on `0.0.0.0`. Scan the rendered QR code from a phone on the same Wi-Fi network. Click **Restore Localhost** anytime — localhost binding is also restored automatically when the service stops.

### MCP Integration (AI Assistants)
Add `/Applications/DevPanel.app/Contents/MacOS/devpanel-mcp` as an MCP stdio server in your AI client (snippet available inside **MCP & Security**). Optional localhost Streamable HTTP mode:

```bash
/Applications/DevPanel.app/Contents/MacOS/devpanel-mcp --http --port 39742
```

Send `Authorization: Bearer <token>` using the token shown in **MCP & Security**.
