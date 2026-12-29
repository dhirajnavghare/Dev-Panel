# DevPanel Security Architecture

Security is enforced as a release gate across every subsystem in DevPanel.

## Core Invariants

1. **No Untrusted Auto-Execution**:
   - Every repository-detected service, custom action, custom-detector service, and history-imported command starts with `approval.approved = false`.
   - `devpanel-core::security::approval` computes a SHA-256 fingerprint over `(command, args, use_shell, cwd, env)`. Editing any field invalidates approval until re-approved by the user.
2. **Secret Protection & Redaction**:
   - `.env` values whose keys match sensitive patterns (`SECRET`, `TOKEN`, `PASSWORD`, `API_KEY`, `AUTH`, `PRIVATE`, `DSN`, `DATABASE_URL`, `AWS_`, `OPENAI_`, `ANTHROPIC_`, `STRIPE_`, etc.) are masked in the UI and dynamically registered with `SecretRedactor`.
   - Log ingestion, audit events, history previews, and MCP responses run through `SecretRedactor` (covering URL credentials, `Authorization: Bearer/Basic`, AWS/GitHub/Stripe/Slack/OpenAI/JWT tokens, PEM private keys, CLI `-p`/`--password` flags, and `KEY=value` assignments).
   - Secret values are never persisted into TOML configuration or log buffers.
3. **Process Supervision & PID-Reuse Safety**:
   - Services spawn in isolated POSIX process groups (`process_group(0)`).
   - Before sending any signal (`SIGTERM` or `SIGKILL`), `verify_ownership()` validates via macOS `libproc` (`PROC_PIDTBSDINFO`) that:
     - `pid > 1` and `pid != self_pid` and `pgid != self_pgid`.
     - `live.uid == current_euid`.
     - `live.pbi_start_tvsec == recorded.start_time_sec` and `live.pbi_start_tvusec == recorded.start_time_usec`.
   - Descendant orphan cleanup snapshots and verifies child identities individually before signaling.
4. **No Automatic Privilege Escalation (`sudo`)**:
   - Destructive and privileged commands (`sudo`, `doas`, `su`, `pkexec`, `rm -rf /`, `dd if=`, `mkfs`, `diskutil erase`, `curl | sh`, fork bombs, `DROP DATABASE`, `git reset --hard`, `git clean -fd`, etc.) are blocked by `cmd_safety::analyze_command`.
   - System service control operates strictly inside the user's `gui/<uid>` LaunchAgent domain and Homebrew user services.
5. **History Discovery Privacy**:
   - Shell history scanning is strictly **opt-in** (`opted_in = false` by default).
   - History files are decoded and analyzed strictly in memory; raw history bytes are dropped before returning and never persisted.
   - Blocked commands are flagged visually and excluded from import.
   - Redacted command previews containing `[REDACTED]` are never imported as executable commands.
6. **LAN Exposure Safety**:
   - Disabled by default (`lan.enabled = false`).
   - Requires explicit per-service user confirmation modal before binding to `0.0.0.0`.
   - Automatically restores localhost binding policy when a service stops or fails relaunch lease verification.
7. **MCP & Local IPC Hardening**:
   - `devpanel.sock` resides inside a `0700` directory with file mode `0600`.
   - Both server and client verify Unix peer UID via `getpeereid`.
   - Only 7 strictly typed tools exist (`list_projects`, `list_services`, `get_service_status`, `start_service`, `stop_service`, `restart_service`, `read_logs`). No arbitrary shell execution exists anywhere.
   - `read_logs` is bounded to max 500 lines and doubly secret-redacted.
   - Optional `--http` Streamable HTTP binds strictly to `127.0.0.1:<port>`, requires per-install 256-bit bearer token (constant-time comparison via `subtle`), and validates both `Host` and `Origin` headers to prevent DNS rebinding and cross-site browser attacks.
8. **Configuration Integrity**:
   - All files use atomic write-fsync-chmod-rename.
   - Schema migrations and edits write timestamped `0600` backups.
   - Corrupted TOML files are quarantined with `.corrupt.<timestamp>.toml` backups rather than silently discarded.
9. **Path Traversal & Injection Defenses**:
   - `path_safety::resolve_within_root` canonicalizes paths and blocks `..` and symlink escapes.
   - `cmd_safety::validate_safe_id` blocks null bytes, slashes, `..`, and shell metacharacters in IPC identifiers.
