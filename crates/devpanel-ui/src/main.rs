mod app;
mod app_menu;
mod design_system;
mod hotkeys;
mod modals;
mod onboarding;
mod theme;
mod tray;
mod views_files;
mod views_monitor;
mod views_overview;
mod views_productivity;
mod views_services;
mod views_settings;
mod views_utilities;

use devpanel_core::config::AppPaths;
use devpanel_core::runtime::spawn_engine;
use tracing_subscriber::EnvFilter;

fn main() -> std::process::ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let paths = match AppPaths::resolve() {
        Ok(p) => p,
        Err(e) => {
            tracing::error!("Failed to resolve DevPanel configuration paths: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let (engine, events) = match spawn_engine(paths) {
        Ok(pair) => pair,
        Err(e) => {
            tracing::error!("Failed to start DevPanel runtime engine: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };

    let app_icon = build_window_icon();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("DevPanel")
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([920.0, 620.0])
        .with_app_id("com.devpanel.app");
    if let Some(icon) = app_icon {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        persist_window: true,
        ..Default::default()
    };

    match eframe::run_native(
        "DevPanel",
        options,
        Box::new(move |cc| Ok(Box::new(app::DevPanelApp::new(cc, engine, events)))),
    ) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("DevPanel GUI exited with error: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn build_window_icon() -> Option<egui::IconData> {
    let size = 64u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32;
            let fy = y as f32;
            let inside = rounded_rect_sdf(fx, fy, 4.0, 4.0, 56.0, 56.0, 14.0) <= 0.0;
            if !inside {
                continue;
            }
            let idx = ((y * size + x) * 4) as usize;
            let t = fy / size as f32;
            let mut r = (24.0 + 20.0 * (1.0 - t)) as u8;
            let mut g = (36.0 + 52.0 * (1.0 - t)) as u8;
            let mut b = (68.0 + 92.0 * (1.0 - t)) as u8;

            let bar_left = (15..=22).contains(&x) && (18..=46).contains(&y);
            let panel_top = (25..=49).contains(&x) && (18..=24).contains(&y);
            let status_dot = ((fx - 30.0).powi(2) + (fy - 34.0).powi(2)).sqrt() <= 4.2;
            let line1 = (38..=49).contains(&x) && (32..=36).contains(&y);
            let line2 = (26..=45).contains(&x) && (41..=45).contains(&y);

            if bar_left || panel_top || line1 || line2 {
                r = 240;
                g = 246;
                b = 255;
            }
            if status_dot {
                r = 52;
                g = 211;
                b = 153;
            }
            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = 255;
        }
    }
    Some(egui::IconData {
        rgba,
        width: size,
        height: size,
    })
}

fn rounded_rect_sdf(x: f32, y: f32, left: f32, top: f32, w: f32, h: f32, radius: f32) -> f32 {
    let cx = left + w * 0.5;
    let cy = top + h * 0.5;
    let qx = (x - cx).abs() - (w * 0.5 - radius);
    let qy = (y - cy).abs() - (h * 0.5 - radius);
    let out = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let inside = qx.max(qy).min(0.0);
    out + inside - radius
}
