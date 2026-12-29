# Build, Packaging & Release Guide

## Prerequisites

- macOS on Apple Silicon (`arm64`) or Intel (`x86_64`)
- Rust `1.92+` (`rustup`)
- Xcode Command Line Tools (`xcode-select --install`) for `clang`, `codesign`, `iconutil`, `sips`
- Python 3 (built into macOS Command Line Tools) for icon generation

## Development Commands

```bash
# Format, lint, check, and test everything
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace --all-targets
cargo test --workspace

# Run debug GUI directly
cargo run -p devpanel-ui

# Run MCP server over stdio
cargo run -p devpanel-mcp
```

## Building `DevPanel.app`

```bash
# Ad-hoc signed Release bundle (default)
./scripts/package-macos.sh

# Signed with a local Developer ID / Apple Development certificate
CODESIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" ./scripts/package-macos.sh
```

The script outputs `dist/DevPanel.app` containing:
- `Contents/Info.plist` (valid `CFBundleIdentifier`, `NSHighResolutionCapable`, `NSLocalNetworkUsageDescription`)
- `Contents/Resources/DevPanel.icns`
- `Contents/MacOS/DevPanel` (Release GUI binary)
- `Contents/MacOS/devpanel-mcp` (Release MCP binary at stable path)

Verify the bundle signature:

```bash
codesign --verify --deep --strict --verbose=2 dist/DevPanel.app
```

Install to `/Applications`:

```bash
rm -rf /Applications/DevPanel.app
cp -R dist/DevPanel.app /Applications/DevPanel.app
```

## Troubleshooting

- **Unsigned / Gatekeeper prompt on another Mac**: sign with a Developer ID Application certificate and notarize via `xcrun notarytool`.
- **Docker Compose warning**: start Docker Desktop, OrbStack, or run `colima start`, then click **Re-check Docker** inside **System Services**.
- **Login-shell PATH missing a tool**: open **Runtimes & Env** and click **Refresh Environment & Runtimes**.
- **MCP socket not found**: ensure `DevPanel.app` is running and `uds_enabled = true` in `~/.config/devpanel/config.toml`.
