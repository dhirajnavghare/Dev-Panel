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

### Before vs After Apple Silicon Optimization (2026-12-29)

| Metric | Before (Unoptimized Release) | After (`thin` LTO + `codegen-units=1` + `strip` + Adaptive 1 Hz Idle) | Change |
|---|---:|---:|---:|
| `DevPanel` binary size | `23,189,584 B` (`22.12 MB`) | `17,417,600 B` (`16.61 MB`) | **`-24.9%`** |
| `devpanel-mcp` binary size | `12,060,112 B` (`11.50 MB`) | `7,511,472 B` (`7.16 MB`) | **`-37.7%`** |
| `DevPanel-0.1.0-macos-arm64.dmg` | — | `11,756,746 B` (`11.21 MB`) | Compressed `UDZO` (`zlib-level=9`) |
| Cold startup to UDS ready (warm cache) | `218.0 ms` | `113.7 ms` (dark) / `146.9 ms` (light) | **`-32.6%` to `-47.8%`** |
| Idle RSS memory | `119.9 MB` | `116.6 – 116.9 MB` | **`-3.0 MB`** |
| Settled idle CPU (adaptive 1 Hz) | — | `0.0% – 0.1%` | Verified via `ps` |
| App `stderr` bytes | `0` | `0` | Clean startup & exit |

*(Earlier cold-cache startup baseline prior to optimizations: `1534.3 ms` including first login-shell capture and uncached disk reads; `97.3 MB` initial window RSS before expanding into the 15-module Control Center.)*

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
