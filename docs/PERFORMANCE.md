# Performance Baselines & Efficiency

Last measured: 2026-12-29 on macOS 27.3.1 (`arm64`, Apple Silicon, 10 cores, 24 GB RAM), Release build (`cargo run --release -p devpanel-core --example perf_bench`).

## Core Engine Benchmarks

| Operation | Dataset | Total Time | Throughput |
|---|---|---|---|
| `parse_ansi_line` (plain fast-path) | 50,000 lines | `6.21 ms` | `8,055,421 lines/sec` |
| `parse_ansi_line` (ANSI SGR) | 20,000 lines | `13.92 ms` | `1,436,493 lines/sec` |
| `SecretRedactor::redact` (multi-pattern + dynamic) | 10,000 lines | `23.87 ms` | `418,889 lines/sec` |
| `LogStore::push` (redact + parse + bounded 5k ring) | 10,000 lines | `10.90 ms` | `917,600 lines/sec` |
| Dependency DAG topological sort | 500 chained nodes | `0.47 ms` | — |
| Zsh history decode & parse | 10,000 entries | `0.98 ms` | — |
| Native macOS `libproc` port scan | 25 live listeners | `1.53 ms` | — |

## Live Packaged App Measurements (`dist/DevPanel.app`, Release `arm64`)

| Metric | Measured Value | Notes |
|---|---|---|
| Cold startup to UDS ready | `1534.3 ms` | Includes login-shell `PATH` capture, Node/Java scan, Docker `/_ping`, `launchctl list`, `libproc` port scan, and `0600` UDS bind |
| Idle RSS memory | `97.3 MB` | Native Metal/`wgpu` GUI window + menu bar status item + Tokio runtime (no Chromium/Electron) |
| Release `DevPanel` binary size | `19 MB` | Unstripped optimized Release build |
| Release `devpanel-mcp` binary size | `11 MB` | Unstripped optimized Release build |

## Key Optimizations Applied

1. **ANSI Plain-Line Fast Path**: Checks `!bytes.contains(&0x1b) && !bytes.contains(&b'\r')` before instantiating the `vte` state machine, yielding >8M lines/sec for plain service logs.
2. **Native `libproc` Instead of Spawning `lsof`**: Scans all user-owned listening TCP/UDP sockets in ~1.5 ms without process-fork overhead (`lsof` is used strictly as a non-privileged fallback when `libproc` returns zero entries).
3. **Bounded Memory & Backpressure**:
   - Bounded ring buffers per service (default 5,000 lines) and merged buffer cap (max 50,000 lines).
   - Bounded UI channels (`256` commands, `256` events) prevent runaway RAM under chatty build watchers.
4. **Zero Heavy Webview Runtime**: Native `eframe`/`egui` + Metal (`wgpu`) avoids bundling Chromium/Electron.

## Reproducing Benchmarks

```bash
cargo run --release -p devpanel-core --example perf_bench
```

## Future Performance Work
- Throttle `ActionUpdated` emissions during high-frequency build bursts instead of sending every line snapshot.
- Add incremental log cursor streaming so the drawer/merged log views only fetch new `seq > last_seq` entries.
- Add CI benchmark trend tracking once baseline tolerance thresholds are calibrated across GitHub macOS runners.
