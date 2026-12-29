# Contributing to DevPanel

Thank you for your interest in making DevPanel better! Whether you're fixing a typo, adding a service template, sharpening the macOS UI, or hardening process supervision, contributions of all sizes are welcome.

## Ways to Contribute

- **Add a safe-by-default template** under `templates/` (PostgreSQL, Redis, frameworks, actions) — validated automatically by `cargo test`.
- **Improve documentation** for beginners or specific stacks (Java, Node.js, PHP/Laravel, Rust, Docker Compose).
- **Report bugs** using the structured bug report template (include DevPanel's redacted **Health Doctor** report!).
- **Tackle `good first issue` or `help wanted` items** in the issue tracker.
- **Contribute Rust features or macOS fixes** across `devpanel-core`, `devpanel-ui`, and `devpanel-mcp`.

## Development Setup

### Prerequisites
- macOS (Apple Silicon `arm64` primary; Intel `x86_64` supported in CI roadmap)
- Rust `1.92+` (`rustup`)
- Xcode Command Line Tools (`xcode-select --install`)

### Build & Run
```bash
git clone https://github.com/dhirajnavghare/Dev-Panel.git
cd Dev-Panel

# Run with an isolated config directory so your personal setup stays untouched
DEVPANEL_CONFIG_DIR=/tmp/devpanel-dev cargo run -p devpanel-ui
```

### Workspace Layout
- `crates/devpanel-core` — Headless engine: config, detection, doctor, supervision, ports, LaunchAgents, history parser, runtimes, LAN QR, UDS IPC.
- `crates/devpanel-ui` — Native macOS GUI (`eframe`/`egui`, `rfd`, `tray-icon`, `muda`).
- `crates/devpanel-mcp` — Scoped MCP server using the official `rmcp` crate.
- `templates/` & `examples/` — Curated TOML templates and ready-to-copy configs.
- `scripts/` — Icon generation and macOS `.app` packaging.

## Quality Checks Before Opening a PR

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo check --workspace --all-targets
cargo test --workspace
```

All PRs adding or modifying templates must pass `crates/devpanel-core/tests/templates_valid.rs`.

## Security Rules for Contributions

Every PR must preserve these non-negotiable invariants:
1. Never execute untrusted repository or community commands without explicit approval (`approved = false` by default).
2. Never invoke `sudo` automatically.
3. Never persist raw shell history or unredacted `.env` secret values.
4. Never weaken PID start-time / UID verification before signaling processes.
5. Never expose arbitrary shell execution over MCP or IPC.
6. Never bind network listeners to `0.0.0.0` by default.
7. Keep `unsafe` usage minimal, documented with `// SAFETY:` comments, and strictly justified (`unsafe_op_in_unsafe_fn = "deny"`).

## Commit Conventions

Use clear, concise Conventional Commits:
- `feat(core): add failure diagnosis rule for port conflicts`
- `fix(ui): preserve scroll position in merged logs`
- `docs: expand Homebrew Cask installation notes`
- `security(ipc): tighten socket permission validation`
- `chore(ci): bump actions/checkout SHA`

## Pull Request Process

1. Keep PRs focused on one logical change.
2. Add unit or integration tests for new behavior or bug fixes.
3. Update relevant documentation (and `CHANGELOG.md` under `[Unreleased]` for user-visible changes).
4. Complete the Pull Request template checklist.

By contributing, you agree to abide by our [Code of Conduct](CODE_OF_CONDUCT.md) and license your contributions under the repository's [MIT License](LICENSE).
