# Privacy Policy & Data Guarantees

DevPanel is built to be **local-first, private by default, and telemetry-free**.

## What DevPanel Does NOT Do

- **No telemetry or analytics**: Zero usage beacons, crash uploaders, or tracking SDKs.
- **No cloud accounts or sync**: All configuration stays strictly on your Mac.
- **No network calls except when you ask**: DevPanel only connects to local services/probes you configure (`127.0.0.1`), local Unix sockets (Docker, `devpanel.sock`), or browser URLs you explicitly click.
- **No raw shell history persistence**: When you explicitly opt in to **History Discovery**, files are read and decoded in memory only and discarded immediately after extracting redacted project suggestions.
- **No secret persistence**: `.env` secret values are never copied into `projects.toml`, `audit.log`, or log ring buffers.

## Local Files Created

- `~/.config/devpanel/` (`0700`): TOML configs and `mcp_token` (`0600`).
- `~/Library/Application Support/DevPanel/` (`0700`): `state.json`, `audit.log`, timestamped `backups/`, and `devpanel.sock` (`0600`).
- Override both via `DEVPANEL_CONFIG_DIR`.

## Redacted Diagnostics Reports

Clicking **Copy Redacted Report** in **Health Doctor** places a summary on your clipboard *only* — DevPanel never uploads it automatically. It runs through `SecretRedactor` before copying, though you should always glance over any pasted text before sharing publicly.
