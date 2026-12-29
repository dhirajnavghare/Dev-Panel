# Threat Model (STRIDE)

Last updated: 2026-12-29

This threat model identifies realistic risks for a local macOS developer control center and honestly documents both mitigations and residual risks.

## Trust Boundaries

1. **Untrusted Repository Boundary**: Cloned projects (`package.json`, `pom.xml`, `compose.yml`, `.env`, custom detectors) may contain malicious scripts or secrets.
2. **Local History Boundary**: `~/.zsh_history`, `~/.bash_history`, and `~/.zsh_sessions/*` contain sensitive commands, tokens, and private paths.
3. **Host OS / Other Users Boundary**: Shared PID space, PID recycling, and multi-user filesystem permissions.
4. **Local Network (LAN) Boundary**: Other devices on Wi-Fi/LAN when a developer explicitly enables QR testing.
5. **AI Agent / Browser Boundary**: MCP clients connecting over UDS or optional localhost HTTP (risk of prompt injection, DNS rebinding, CSRF).
6. **Supply Chain Boundary**: Rust crate dependencies, GitHub Actions, release binaries.

## Threat Analysis

| Threat | STRIDE | Mitigation in DevPanel | Residual Risk / Honest Limitation |
|---|---|---|---|
| Malicious repo script auto-executes on folder open | Elevation / Tampering | All detected services/actions start `approved = false`; SHA-256 fingerprint verified before spawn; editing resets approval | Once a user explicitly approves a script, it executes with their UID permissions |
| Secrets leaked via logs, UI copy, or AI MCP `read_logs` | Information Disclosure | `.env` masking; dynamic exact-value + regex redaction before storage and again before IPC/MCP output | Very short secrets (< 4 chars) or custom encoded/obfuscated tokens may evade pattern detection |
| Destructive/privileged command imported from history | Tampering / Elevation | `cmd_safety::analyze_command` blocks `sudo`, `doas`, `rm -rf /`, `dd`, `curl\|sh`, etc.; blocked entries excluded from import | Novel destructive scripts using indirect scripting (`python -c ...`) still rely on user review |
| Raw shell history persisted to disk | Information Disclosure | Opt-in gate (`opted_in = false`); decoded & analyzed in memory only; buffers dropped immediately | OS swap/crash dumps could theoretically hold transient memory outside DevPanel's control |
| PID reuse causes DevPanel to kill unrelated process | Denial of Service / Tampering | `libproc` verifies `(pid, pbi_start_tvsec, pbi_start_tvusec, uid)` before every signal; refuses PID ≤ 1 and self PGID | Theoretical race window between `verify_ownership` check and `kill()` syscall (tiny on macOS) |
| Path traversal / symlink escape in detectors or backup restore | Tampering / Info Disclosure | `resolve_within_root` canonicalizes and checks `starts_with(canon_root)` | Symlinks pointing outside root are rejected; valid files inside project root are readable |
| Unauthorized local user accessing `devpanel.sock` | Spoofing / Elevation | Parent dir `0700`, socket `0600`, server + client `getpeereid` UID check | Another process already running under the *same* macOS UID can access user-owned files |
| Prompt-injected AI agent running arbitrary shell via MCP | Elevation | Only 7 strictly typed tools exist in `devpanel-mcp` and `IpcRequest`; zero shell tool; `validate_safe_id` on IDs | Prompt-injected agent *can* start/stop approved services or read last 500 redacted log lines |
| Malicious website attacking local MCP HTTP (DNS rebinding / CSRF) | Spoofing | HTTP disabled by default; binds `127.0.0.1` only; constant-time 256-bit Bearer token (`subtle`); strict `Host` and `Origin` allowlists | Token exposure lets a local caller authenticate until rotated |
| Accidental LAN exposure of local DB/app | Information Disclosure | Disabled by default; per-service confirmation modal; automatic localhost restoration when stopped | While active on a trusted Wi-Fi network, nearby LAN devices can reach that bound port |
| Supply-chain compromise in crates or CI | Tampering | `deny.toml`, pinned GitHub Action commit SHAs, least-privilege `GITHUB_TOKEN`, Dependabot, CycloneDX SBOM in releases | Local `cargo-audit` should be run in CI; ad-hoc local builds lack Apple notarization |
