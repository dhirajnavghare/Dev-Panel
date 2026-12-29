# Extension Ecosystem

DevPanel favors **auditable, declarative, safe-by-default extensibility** over arbitrary remote executable plugins.

## Extension Tiers

| Tier | Format | Sandboxing / Safety Model | Best For |
|---|---|---|---|
| **1. Community Templates** | TOML (`templates/`) | Validated in CI; all actions start `approved = false`; loopback defaults | Databases, frameworks, common checks |
| **2. User Config Extensions** | `~/.config/devpanel/*.toml` | Schema-validated (`schema_version = 1`), atomic writes, backups | Personal services, detectors, actions |
| **3. Static Rust `FeatureModule`** | Rust crate trait (`modules.rs`) | Compile-time type safety, reviewed via PR | Deep native integrations |
| **4. MCP Bridge (`devpanel-mcp`)** | JSON-RPC over `0600` UDS / loopback HTTP | Strictly 7 scoped tools, peer UID check, secret redaction | AI coding agents & automations |

See [EXTENDING.md](EXTENDING.md) for copy-pasteable examples of all four extension tiers, and [COMMUNITY_TEMPLATES.md](COMMUNITY_TEMPLATES.md) for the curated template library.
