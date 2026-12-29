# Recommended GitHub Repository Configuration

Use this checklist when configuring the public GitHub repository at `https://github.com/dhirajnavghare/Dev-Panel`.

## About Section

- **Description**: `A beautiful, reliable, secure, open-source macOS control center for local development environments. Built in Rust with scoped MCP support.`
- **Website**: `https://github.com/dhirajnavghare/Dev-Panel#readme` (replace with docs site when deployed)
- **Social Preview Image**: Export a crisp 1280×640 PNG featuring the real app icon + real macOS window capture (never fabricated UI).

## Recommended Discovery Topics

`macos`, `rust`, `developer-tools`, `local-development`, `process-manager`, `devtools`, `mcp`, `model-context-protocol`, `egui`, `homebrew`, `docker-compose`, `laravel`, `spring-boot`, `nextjs`, `open-source`, `apple-silicon`

## Features to Enable

- **Issues** (structured YAML templates already included under `.github/ISSUE_TEMPLATE/`).
- **Discussions** with categories:
  - `Announcements` (releases, roadmaps)
  - `Q&A` (setup & troubleshooting)
  - `Ideas` (product proposals & RFCs)
  - `Show and Tell` (shared templates & workflows)
- **Private vulnerability reporting** (Security tab → Enable) matching [SECURITY.md](../SECURITY.md).
- **Dependabot alerts & security updates** (configured in `.github/dependabot.yml`).

## Recommended Branch Protection (`main`)

- Require pull request before merging (1 approval when co-maintainers join).
- Require status checks to pass before merging:
  - `CI / format-and-lint`
  - `CI / test-macos`
- Require conversation resolution before merging.
- Disallow force pushes and branch deletions.

## Issue Label Taxonomy

| Label | Color | Purpose |
|---|---|---|
| `good first issue` | `#7057ff` | Approachable starter tasks (docs, templates, small UI tweaks) |
| `help wanted` | `#008672` | High-value tasks welcoming community PRs |
| `bug` | `#d73a4a` | Confirmed defect or regression |
| `enhancement` | `#a2eeef` | New feature or workflow improvement |
| `security` | `#b60205` | Security hardening or invariant issue (private reports use Advisories!) |
| `documentation` | `#0075ca` | Docs, guides, examples, or templates |
| `performance` | `#fbca04` | Startup, memory, CPU, log-ingestion, or benchmark work |
| `macOS` | `#1d76db` | macOS-specific (`libproc`, `launchd`, AppKit, signing) |
| `architecture` | `#5319e7` | Cross-cutting design or cross-platform trait work |

## Starter Community Issue Ideas (Real Backlog)

1. `good first issue` — Add a safe-by-default TOML template for a new stack (e.g. Elixir Phoenix, Go Fiber, or SvelteKit) under `templates/`.
2. `good first issue` — Expand `doctor::diagnose_failure` rules with additional framework hints (e.g., Next.js SWC mismatch, Vite ESBuild permission error).
3. `help wanted` — Verify and document Intel Mac (`x86_64-apple-darwin`) Release build & runtime behavior.
4. `help wanted` — VoiceOver accessibility label review across `devpanel-ui` controls and modals.
5. `architecture` — Extract `PlatformBackend` trait in `devpanel-core` to prepare for future Linux backend support.

## Release Announcement Template

```markdown
## DevPanel vX.Y.Z

Highlights:
- ...

Security & Verification:
- SHA-256 checksums and CycloneDX SBOM attached to this release.
- Signed with: [Developer ID (notarized) | ad-hoc local signature — see docs/BUILD_AND_RELEASE.md].

Full changelog: see CHANGELOG.md.
```
