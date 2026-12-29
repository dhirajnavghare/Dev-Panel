# Native macOS GUI Audit & Resolution

This report documents the comprehensive native macOS GUI audit conducted under Section 11 across `crates/devpanel-ui/src/` (14 modules).

## Defects Found & Fixed

| # | Area | Defect | Resolution | File |
|---|---|---|---|---|
| 1 | WCAG 2.2 AA Contrast (Dark) | `accent` (`#3B82F6`) on dark card was `4.33:1`, and white button text on `#3B82F6` was `3.68:1` (both `< 4.5:1`) | Split `accent` (`#60A5FA` text/icons on dark cards) from `accent_fill` (`#2563EB`, `5.17:1` w/ white button text) | [theme.rs](../crates/devpanel-ui/src/theme.rs), [design_system.rs](../crates/devpanel-ui/src/design_system.rs) |
| 2 | WCAG 2.2 AA Contrast (Light) | `ok` (`4.36`), `warn` (`4.23`), `accent` on sidebar (`4.44`), and `info` on sidebar (`4.29`) fell below `4.5:1` | Tuned light tokens (`ok`: `10,112,75`; `warn`: `146,80,6`; `accent`/`accent_fill`: `29,78,216`; `info`: `7,96,158`; `err`: `185,28,28`) — **all pairs ≥ 4.5:1** enforced by unit test | [theme.rs](../crates/devpanel-ui/src/theme.rs), [design_system.rs](../crates/devpanel-ui/src/design_system.rs) |
| 3 | Reduced Motion | Ignored macOS Accessibility **Reduce Motion** preference | Reads `com.apple.universalaccess reduceMotion` once at runtime and sets `style.animation_time = 0.0` | [theme.rs](../crates/devpanel-ui/src/theme.rs) |
| 4 | Sidebar Overflow | 16 nav items + headers + profiles lacked a `ScrollArea`, clipping/overlapping the footer at `620pt` min window height | Wrapped navigation list in `egui::ScrollArea::vertical().id_salt("sidebar_nav_scroll")` with pinned brand header & footer | [app.rs](../crates/devpanel-ui/src/app.rs) |
| 5 | Window Persistence | `eframe::NativeOptions::persist_window` was not explicitly enabled | Enabled `persist_window: true` so size/position/full-screen persist across launches | [main.rs](../crates/devpanel-ui/src/main.rs) |
| 6 | Keyboard Focus Rings & VoiceOver | `Quick Search…` sidebar trigger lacked `WidgetInfo`; nav items, buttons, and icon buttons lacked visible keyboard focus rings and disabled styling | Added `WidgetInfo::labeled` on `Quick Search…`, 2px `p.accent` focus rings on `nav_item`, `icon_button`, and `styled_button`, plus dimmed disabled states respecting `ui.is_enabled()` | [design_system.rs](../crates/devpanel-ui/src/design_system.rs), [app.rs](../crates/devpanel-ui/src/app.rs) |
| 7 | File Explorer Icons & Disabled States | Back/Forward/Parent reused `Restart`/`ExternalLink`/`Folder` icons and stayed visually clickable when stacks were empty | Added crisp vector `Icon::ArrowLeft`, `Icon::ArrowRight`, `Icon::ArrowUp` and wrapped buttons in `add_enabled_ui` | [design_system.rs](../crates/devpanel-ui/src/design_system.rs), [views_files.rs](../crates/devpanel-ui/src/views_files.rs) |
| 8 | Narrow-Width Input Safety | `available_width() - 190.0` / `- 44.0` / `- 48.0` lacked lower bounds | Clamped with `.max(120.0)` across Explorer path bar, Command Palette, and Quick Launcher | [views_files.rs](../crates/devpanel-ui/src/views_files.rs), [modals.rs](../crates/devpanel-ui/src/modals.rs), [views_productivity.rs](../crates/devpanel-ui/src/views_productivity.rs) |
| 9 | Focus Hijacking | Command Palette & Quick Launcher called `te.request_focus()` unconditionally every frame | Changed to focus only when `ctx.memory(\|m\| m.focused().is_none())` | [modals.rs](../crates/devpanel-ui/src/modals.rs), [views_productivity.rs](../crates/devpanel-ui/src/views_productivity.rs) |
| 10 | Blocking Environment Audit | `LoginShellEnv::capture(None)` ran synchronously on UI thread (up to 4s freeze) | Moved to background thread (`env_rx`) with spinner and `horizontal_wrapped` tab row | [views_monitor.rs](../crates/devpanel-ui/src/views_monitor.rs) |
| 11 | Hardcoded Compare Projects | `EnvTab::Compare` always compared `projects[0]` vs `projects[1]` | Added `ComboBox` left/right project selectors | [views_monitor.rs](../crates/devpanel-ui/src/views_monitor.rs) |
| 12 | Blocking System Summary & Blank Loading | `collect_system_summary()` ran synchronously on UI thread; no loading card while `sys_summary` was `None` | Moved to background thread (`sys_rx`) with loading spinner card | [views_utilities.rs](../crates/devpanel-ui/src/views_utilities.rs) |
| 13 | Hosts Preview Usability | Generated `/etc/hosts` preview lacked Copy/Clear buttons | Added **Copy Preview** (w/ toast feedback) and **Clear Preview** | [views_utilities.rs](../crates/devpanel-ui/src/views_utilities.rs) |
| 14 | KPI Tile Layout & Right-Edge Clipping *(visual review)* | `metric_tile` laid children horizontally inside `horizontal_wrapped`, clipping `Port Conflicts` off the right edge | Explicit `ui.vertical` inside `metric_tile` + responsive 4-column (`>=760pt`) / 2×2 grid (`<760pt`) in Overview | [design_system.rs](../crates/devpanel-ui/src/design_system.rs), [views_overview.rs](../crates/devpanel-ui/src/views_overview.rs) |
| 15 | Empty-State Button Alignment *(visual review)* | Action buttons sat left-aligned under centered heading/description | Centered action row dynamically via measured cached width | [design_system.rs](../crates/devpanel-ui/src/design_system.rs) |
| 16 | Dark Mode Titlebar Mismatch *(visual review)* | macOS window titlebar stayed white in Dark Mode | Sent `egui::ViewportCommand::SetTheme(SystemTheme::Dark / Light)` inside `apply_theme` | [theme.rs](../crates/devpanel-ui/src/theme.rs) |
| 17 | Sidebar Row Density *(visual review)* | `PROFILES` scrolled right below fold at `820pt` height | Tightened `nav_item` height from `30pt` → `27pt` so all 16 items + `PROFILES` (`Fullstack`, `Backend Only`) fit cleanly above pinned `+ Add Project` | [design_system.rs](../crates/devpanel-ui/src/design_system.rs) |

## Verification & Honest Limitations

- **Automated checks:**
  - `cargo fmt --all -- --check`: **PASS**
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`: **PASS** (0 warnings)
  - `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`: **PASS** (0 warnings)
  - `cargo test --workspace`: **PASS (41/41)** (including `dark_and_light_palettes_meet_wcag_aa_contrast`)
- **Debug + Release builds & Packaging:** `cargo build --workspace` (PASS) and `./scripts/package-macos.sh` (PASS — `plutil -lint OK`, `codesign --verify --deep --strict` valid ad-hoc `-`).
- **Live macOS Runtime & Visual Verification:**
  - Alive with empty `stderr`, cold UDS startup `980.9 ms`, idle RSS `112.4 MB`, `0o700` dir / `0o600` socket, bundled `devpanel-mcp` returned strictly 7 tools.
  - Real macOS screenshots captured (`screencapture -x -t png`) and visually inspected for **Setup Wizard (Dark)**, **Overview (Dark — before & after fix)**, and **Overview (Light — before & after fix)**: confirmed matched Dark/Light native macOS titlebar, balanced unclipped 4-column KPI row, centered empty-state buttons, and full visible sidebar including `PROFILES`.
- **Honest limitations:** Interactive VoiceOver spoken walk-through, trackpad gesture QA, OS-level Finder drag-and-drop inside `egui` tables, per-screen scripted click-through across every sub-tab/modal, and Intel (`x86_64`) hardware testing require interactive desktop / Intel runner testing. The `⌥␣` badge next to `Quick Launcher` uses a subtle open-box space symbol in SF Pro (`U+2423`), functional and legible but slated for a tiny `"⌥Space"` polish if desired.
