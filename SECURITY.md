# Security Policy

DevPanel manages local development processes, environment variables, shell history imports, and optional AI agent integrations (MCP). We treat security vulnerabilities with the highest priority.

## Supported Versions

| Version | Supported |
|---|---|
| `0.1.x` | Yes |
| `< 0.1.0` | No |

## Reporting a Vulnerability

**Please do NOT open a public GitHub issue for security vulnerabilities.**

Instead, please report privately via one of these channels:
1. **GitHub Security Advisories (preferred):** Open a private vulnerability report under the repository's **Security → Advisories → Report a vulnerability** tab (`https://github.com/dhirajnavghare/Dev-Panel/security/advisories/new`).
2. **Direct contact:** If private advisories are unavailable, open a minimal issue asking the maintainer for a private security contact channel *without* including exploit details, secrets, or reproduction payloads.

Please include:
- Affected DevPanel version and macOS version/architecture.
- Component involved (e.g., command approval, `.env` redaction, process supervision, history parser, LAN QR, UDS IPC, or MCP HTTP).
- Clear steps to reproduce and potential impact.

## Response Targets

- Initial acknowledgment: within **72 hours** (best effort for an independent open-source project).
- Triage & fix plan: within **7 days**.
- Coordinated disclosure: after a patched release is available.

## Scope & Honest Security Boundaries

DevPanel enforces strong local-first safeguards (see [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md) and [docs/SECURITY_ARCHITECTURE.md](docs/SECURITY_ARCHITECTURE.md)), **but no desktop tool running developer processes can claim to be completely secure**.

### In Scope
- Bypassing SHA-256 command approval gating.
- Secret leakage in logs, audit logs, history previews, or MCP responses.
- Signaling or killing unrelated or foreign-UID processes / PID reuse bypasses.
- Arbitrary shell execution or path traversal via IPC, MCP, TOML detectors, or backup restore.
- Unauthorized LAN exposure without explicit user confirmation.
- Bypassing MCP HTTP bearer auth, `Host`, or `Origin` validation.

### Out of Scope / Known Limitations
- Malware already running with the same macOS UID as the user (can read `~/.config/devpanel/` or `devpanel.sock` directly under standard Unix DAC permissions).
- Commands the user explicitly approves to execute — once approved, a build script runs with your user account's permissions.
- Dynamic secrets shorter than 4 characters or secrets encoded/obfuscated in logs by a child process (best-effort pattern redaction cannot catch arbitrary encodings).
- Ad-hoc signed local builds triggering macOS Gatekeeper warnings when downloaded from third-party mirrors prior to Developer ID notarization.
