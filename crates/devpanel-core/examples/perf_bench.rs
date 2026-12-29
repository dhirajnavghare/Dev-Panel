use devpanel_core::history::parser::{HistorySource, parse_zsh_history_bytes};
use devpanel_core::models::LogStream;
use devpanel_core::process::logs::{LogStore, parse_ansi_line};
use devpanel_core::security::SecretRedactor;
use devpanel_core::system::{build_dependency_plan, discover_listening_ports};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

fn main() {
    println!("=== DevPanel Core Performance Benchmarks ===");
    println!("OS: {} ({})", std::env::consts::OS, std::env::consts::ARCH);

    // 1. Plain log ANSI fast-path (50,000 lines)
    let plain_sample = "INFO  [2026-12-29T09:00:00Z] HTTP GET /api/v1/projects 200 OK (12ms)";
    let t0 = Instant::now();
    for _ in 0..50_000 {
        let _ = parse_ansi_line(plain_sample);
    }
    let dt = t0.elapsed();
    println!(
        "1. parse_ansi_line (plain fast-path, 50k lines): {:.2}ms ({:.0} lines/sec)",
        dt.as_secs_f64() * 1000.0,
        50_000.0 / dt.as_secs_f64()
    );

    // 2. ANSI colored log line parsing (20,000 lines)
    let ansi_sample = "\x1b[1;32mREADY\x1b[0m compiled client in \x1b[38;2;97;175;239m412ms\x1b[0m";
    let t1 = Instant::now();
    for _ in 0..20_000 {
        let _ = parse_ansi_line(ansi_sample);
    }
    let dt1 = t1.elapsed();
    println!(
        "2. parse_ansi_line (ANSI SGR, 20k lines):        {:.2}ms ({:.0} lines/sec)",
        dt1.as_secs_f64() * 1000.0,
        20_000.0 / dt1.as_secs_f64()
    );

    // 3. Secret redaction throughput (10,000 lines)
    let redactor = Arc::new(SecretRedactor::new());
    redactor.register_secret("my-env-secret-value-abcdef");
    let sec_line = "connecting mysql://dev:topsecret@127.0.0.1/app Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abc key=my-env-secret-value-abcdef";
    let t2 = Instant::now();
    for _ in 0..10_000 {
        let _ = redactor.redact(sec_line);
    }
    let dt2 = t2.elapsed();
    println!(
        "3. SecretRedactor::redact (10k lines):           {:.2}ms ({:.0} lines/sec)",
        dt2.as_secs_f64() * 1000.0,
        10_000.0 / dt2.as_secs_f64()
    );

    // 4. End-to-end LogStore ingestion (redact + parse + ring buffer, 10,000 lines)
    let store = LogStore::new(5_000, redactor);
    let t3 = Instant::now();
    for _ in 0..10_000 {
        store.push("svc-1", "api", LogStream::Stdout, plain_sample);
    }
    let dt3 = t3.elapsed();
    println!(
        "4. LogStore::push (bounded 5k, 10k lines):       {:.2}ms ({:.0} lines/sec)",
        dt3.as_secs_f64() * 1000.0,
        10_000.0 / dt3.as_secs_f64()
    );

    // 5. Dependency DAG sort (500 chained nodes)
    let mut deps = BTreeMap::new();
    for i in 0..500usize {
        if i == 0 {
            deps.insert(format!("svc-{i}"), Vec::new());
        } else {
            deps.insert(format!("svc-{i}"), vec![format!("svc-{}", i - 1)]);
        }
    }
    let t4 = Instant::now();
    let plan = build_dependency_plan(&["svc-499".into()], &deps).unwrap();
    let dt4 = t4.elapsed();
    println!(
        "5. Dependency DAG sort (500 nodes, {} waves):   {:.2}ms",
        plan.startup_waves.len(),
        dt4.as_secs_f64() * 1000.0
    );

    // 6. Zsh metafied history parse (10,000 entries)
    let mut hist = String::with_capacity(600_000);
    for i in 0..10_000 {
        hist.push_str(&format!(": 1735450{i:03}:0;npm run dev --port 3000\n"));
    }
    let t5 = Instant::now();
    let parsed = parse_zsh_history_bytes(hist.as_bytes(), HistorySource::Zsh);
    let dt5 = t5.elapsed();
    println!(
        "6. Zsh history parse ({} entries):            {:.2}ms",
        parsed.len(),
        dt5.as_secs_f64() * 1000.0
    );

    // 7. Native macOS libproc port discovery
    let t6 = Instant::now();
    let ports = discover_listening_ports(&[], &BTreeMap::new());
    let dt6 = t6.elapsed();
    println!(
        "7. Native macOS port scan ({} listeners):       {:.2}ms",
        ports.len(),
        dt6.as_secs_f64() * 1000.0
    );
}
