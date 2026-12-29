# Research: Product Opportunities

Last updated: 2026-12-29

Translating findings from [COMPETITIVE_ANALYSIS.md](COMPETITIVE_ANALYSIS.md) into concrete, high-value product investments for DevPanel.

| Opportunity | Developer Pain Solved | Differentiation | Security / Privacy Impact | Decision |
|---|---|---|---|---|
| **Built-in Environment Doctor & Failure Diagnosis** | Silent failures in Colima/Docker, missing `PATH`/`JAVA_HOME`, `EADDRINUSE`, unapproved commands | Actionable plain-English diagnosis & copyable redacted bug-report summary | Strictly read-only, secret-redacted | **Implement now (P0/P1)** |
| **Interactive First-Run Onboarding Wizard** | Beginners and busy engineers shouldn't have to read docs to start their first project | Guided 7-step native flow with live detection & explicit command approval | Reinforces review-before-execute habit | **Implement now (P1)** |
| **Keyboard-First Navigation & Enhanced `Cmd+K`** | Context switching friction cited by Raycast/Warp users | Instant `Cmd+K` with `↑`/`↓`/`Enter`, `Cmd+O`, `Cmd+D`, `Cmd+L`, `Cmd+Shift+H` | Local-only | **Implement now (P1)** |
| **Curated Safe-by-Default Service & Detector Templates** | Manual YAML/TOML setup fatigue in Colima/Overmind/Tilt | Verified templates for Postgres, MySQL, Redis, MongoDB, Elastic, RabbitMQ, MinIO, Mailpit, Astro, Django, Go, FastAPI, Rails | Loopback defaults, unapproved until reviewed | **Implement now (P2)** |
| **ANSI Fast-Path & Measurable Perf Baselines** | High CPU/RAM in Electron/Docker Desktop/Tilt | Sub-millisecond log parsing fast path + real benchmark harness | Zero new dependencies | **Implement now (P3)** |
| **Backup Restore in UI** | Fear of losing workspace config during edits/upgrades | One-click restore of timestamped `0600` config backups | Atomic write + validation before restore | **Implement now (P0)** |
| **Scoped MCP for AI Coding Agents** | Unsafely giving AI agents raw shell access | Exactly 7 typed tools over `0600` UDS with peer UID check & bounded redacted logs | Strictly safer than raw shell MCP | **Already implemented; refine docs & templates** |
| **One-Click Fullstack Workspace Profiles** | Remembering 4–6 terminal tabs across monorepo services | Named profiles with DAG startup waves & readiness probes | Reuses existing approval gates | **Already implemented; add templates** |
| **Community Template Registry (Signed Index)** | Discovering stack presets contributed globally | Future curated PR-reviewed index | Requires signature/review policy | **Planned (P4)** |
| **Team-Shareable `devpanel.toml` Repo Manifest** | Onboarding teammates consistently without forcing Docker | Declarative repo manifest where *every* command still requires local user approval | Must preserve SHA-256 local approval gate | **Planned (P4)** |
| **Linux & Windows Native Backends** | Mixed-OS teams (OrbStack/Herd weakness) | Abstracted `PlatformBackend` trait over macOS `libproc`/launchd | Same security invariants per OS | **Planned (P4; roadmap documented)** |

## Explicitly Rejected Ideas (Scope Discipline)
- **Full code editor / IDE features**: Keep DevPanel focused as a control center.
- **Cloud accounts, sync, or telemetry**: Violates local-first privacy commitment.
- **Unrestricted shell execution over MCP**: Violates core security invariant.
- **Arbitrary remote plugin binaries**: High supply-chain risk; prefer declarative TOML and reviewed static Rust `FeatureModule`s.
