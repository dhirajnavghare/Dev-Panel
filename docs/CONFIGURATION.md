# DevPanel Configuration Reference

All configuration files use TOML with `schema_version = 1`.

## Directories & Environment Override

| Path | Purpose |
|---|---|
| `~/.config/devpanel/` | Primary configuration (`config.toml`, `projects.toml`, `profiles.toml`, `detectors.toml`, `services.toml`, `actions.toml`, `mcp_token`) |
| `~/Library/Application Support/DevPanel/` | Runtime state (`state.json`, `backups/`, `audit.log`, `devpanel.sock`) |
| `$DEVPANEL_CONFIG_DIR` | Redirects config to `$DEVPANEL_CONFIG_DIR` and data to `$DEVPANEL_CONFIG_DIR/data` (useful for testing/isolation) |

All directories are enforced to mode `0700`; config files, backups, audit logs, token file, and `devpanel.sock` are enforced to mode `0600`.

## Files

### `config.toml`

```toml
schema_version = 1

[general]
theme = "dark"                   # "dark" | "light" | "system"
log_buffer_lines = 5000          # 100..=200000
stop_grace_period_ms = 5000      # 250..=60000
close_to_tray = true
default_quit_action = "ask"      # "ask" | "stop_all" | "detach"
capture_login_shell_env = true

[history]
opted_in = false                 # MUST be explicitly enabled by user
include_zsh = false
include_bash = false
include_terminal_sessions = false
scan_roots = []

[lan]
enabled = false                  # Disabled by default; still confirms per service
auto_restore_on_stop = true

[mcp]
uds_enabled = true
http_enabled = false
http_port = 39742
max_log_lines = 500              # 1..=2000 (IPC caps at 500)

[crash_recovery]
policy = "disabled"              # "disabled" | "on_failure" | "always"
max_retries = 3
initial_delay_ms = 1000
multiplier = 2.0
max_delay_ms = 30000
healthy_reset_secs = 60
```

### `projects.toml`
Stores registered projects, stack metadata, editable service definitions, dependency edges (`depends_on`), readiness probes (`tcp`/`http`), runtime version pins (`node_version`/`java_version`), custom actions, and SHA-256 `approval` records.

### `profiles.toml`
Stores `groups` and named start `profiles` (defaults include **Fullstack** and **Backend Only** templates).

### `detectors.toml`, `services.toml`, `actions.toml`
User-extensible TOML definitions. See [EXTENDING.md](EXTENDING.md) for complete copy-pasteable examples.

## Migrations & Recovery

- Legacy TOML files lacking `schema_version` are treated as `v0`, backed up to `backups/*.pre_migrate.<ts>.toml`, migrated to `v1`, validated, and atomically saved.
- Files with a `schema_version` higher than supported fail loudly with `UnsupportedSchemaVersion` rather than overwriting newer config data.
- Invalid or corrupted TOML files are backed up to `backups/*.corrupt.<ts>.toml`, reported as a visible warning banner in the UI, and recovered cleanly with defaults.
