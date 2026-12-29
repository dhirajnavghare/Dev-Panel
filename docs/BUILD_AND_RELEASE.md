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

- **Unsigned / Gatekeeper prompt on another Mac**: see [FREE_DISTRIBUTION_AND_UPDATES.md](FREE_DISTRIBUTION_AND_UPDATES.md) for legitimate **System Settings → Privacy & Security → Open Anyway** steps (free ad-hoc builds require no paid Apple Developer Program membership), or pass `CODESIGN_IDENTITY` + notarization secrets later for zero-warning distribution.
- **Docker Compose warning**: start Docker Desktop, OrbStack, or run `colima start`, then click **Re-check Docker** inside **System Services**.
- **Login-shell PATH missing a tool**: open **Runtimes & Env** and click **Refresh Environment & Runtimes**.
- **MCP socket not found**: ensure `DevPanel.app` is running and `uds_enabled = true` in `~/.config/devpanel/config.toml`.

## DMG & Free Signed Auto-Updates

```bash
# Build compressed UDZO DMG + SHA-256 checksum
./scripts/package-dmg.sh

# Generate Ed25519 release signing keypair (store private key in GitHub Secret DEVPANEL_UPDATE_SIGNING_KEY)
cargo run -p devpanel-core --example update_signer -- keygen
```

Full setup instructions for direct website downloads, dual-arch GitHub Releases, and signed auto-updates are in [FREE_DISTRIBUTION_AND_UPDATES.md](FREE_DISTRIBUTION_AND_UPDATES.md).
