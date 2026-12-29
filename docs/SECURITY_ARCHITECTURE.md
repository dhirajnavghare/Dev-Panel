# Security Architecture

This document explains how DevPanel implements its security invariants. For disclosure instructions and known limitations, see root [SECURITY.md](../SECURITY.md); for adversarial analysis, see [THREAT_MODEL.md](THREAT_MODEL.md).

## Defense-in-Depth Layers

```text
Untrusted Repo / History / Templates / MCP Client
          │
          ▼
[Layer 1] Static Safety Filter (cmd_safety.rs)
          - Blocks sudo, doas, su, rm -rf /, dd, mkfs, curl|sh, DROP DATABASE, etc.
          - Blocks null bytes and unsafe IPC identifiers (validate_safe_id).
          │
          ▼
[Layer 2] SHA-256 Command Approval Gate (approval.rs)
          - Hashes (command, args, use_shell, cwd, env).
          - Refuses execution unless user explicitly approved that exact fingerprint.
          │
          ▼
[Layer 3] Secret Masking & Redaction (env_file.rs, secrets.rs)
          - Masks sensitive .env keys in UI.
          - Dynamic + pattern scrubbing BEFORE logs, audit events, history previews, or MCP leave memory.
          │
          ▼
[Layer 4] Process Isolation & macOS libproc Verification (platform.rs, supervisor.rs)
          - Spawns in isolated process group (`process_group(0)`).
          - Checks PID > 1, PGID != self, live UID == euid, and exact `(start_tvsec, start_tvusec)`.
          │
          ▼
[Layer 5] Local Storage, IPC & MCP Boundaries (config/mod.rs, ipc/mod.rs, devpanel-mcp)
          - Dirs 0700, files & devpanel.sock 0600, atomic write-fsync-rename.
          - Server & client verify Unix peer UID via `getpeereid`.
          - Strictly 7 typed MCP tools (zero shell tool), max 500 redacted log lines.
          - Optional HTTP binds 127.0.0.1 only, constant-time Bearer token, Host & Origin allowlists.
```

## Safe Defaults Summary

- `lan.enabled = false` (per-service confirmation modal required).
- `history.opted_in = false` (in-memory-only processing after explicit consent).
- `mcp.http_enabled = false` (loopback-only with 256-bit CSPRNG token when run).
- `approval.approved = false` on every repo-detected, custom-detector, template, and history-imported command.
- `unsafe_op_in_unsafe_fn = "deny"` enabled workspace-wide.
