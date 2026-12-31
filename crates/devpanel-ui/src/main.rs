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
            let _ = rfd::MessageDialog::new()
                .set_title("DevPanel Startup Error")
                .set_description(format!("Failed to resolve configuration paths:\n{e}"))
                .set_level(rfd::MessageLevel::Error)
                .show();
            return std::process::ExitCode::FAILURE;
        }
    };
    let (engine, events) = match spawn_engine(paths) {
        Ok(pair) => pair,
        Err(e) => {
            tracing::error!("Failed to start DevPanel runtime engine: {e}");
            let _ = rfd::MessageDialog::new()
                .set_title("DevPanel Startup Error")
                .set_description(format!("Failed to start background runtime engine:\n{e}"))
                .set_level(rfd::MessageLevel::Error)
                .show();
            return std::process::ExitCode::FAILURE;
        }
    };

    let app_icon = build_window_icon();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("DevPanel")
        .with_inner_size([1220.0, 760.0])
        .with_min_inner_size([720.0, 560.0])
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
            let _ = rfd::MessageDialog::new()
                .set_title("DevPanel Error")
                .set_description(format!("DevPanel exited unexpectedly:\n{e}"))
                .set_level(rfd::MessageLevel::Error)
                .show();
            std::process::ExitCode::FAILURE
        }
    }
}

fn build_window_icon() -> Option<egui::IconData> {
    let size = 256u32;
    let s = size as f32 / 64.0;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let fx = (x as f32 + 0.5) / s;
            let fy = (y as f32 + 0.5) / s;
            let d = rounded_rect_sdf(fx, fy, 4.0, 4.0, 56.0, 56.0, 14.0);
            let cov = (0.5 - d * s * 0.5).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let idx = ((y * size + x) * 4) as usize;
            let t = fy / 64.0;
            let mut r = 24.0 + 20.0 * (1.0 - t);
            let mut g = 36.0 + 52.0 * (1.0 - t);
            let mut b = 68.0 + 92.0 * (1.0 - t);

            let bar_left = rounded_rect_sdf(fx, fy, 15.0, 18.0, 7.5, 28.0, 2.0);
            let panel_top = rounded_rect_sdf(fx, fy, 25.5, 18.0, 23.5, 6.5, 2.0);
            let status_d = ((fx - 30.0).powi(2) + (fy - 34.0).powi(2)).sqrt() - 4.1;
            let line1 = rounded_rect_sdf(fx, fy, 38.0, 32.0, 11.0, 4.2, 2.0);
            let line2 = rounded_rect_sdf(fx, fy, 26.0, 41.0, 19.0, 4.2, 2.0);

            let white_d = bar_left.min(panel_top).min(line1).min(line2);
            let white_a = (0.5 - white_d * s * 0.5).clamp(0.0, 1.0);
            r = r * (1.0 - white_a) + 240.0 * white_a;
            g = g * (1.0 - white_a) + 246.0 * white_a;
            b = b * (1.0 - white_a) + 255.0 * white_a;

            let dot_a = (0.5 - status_d * s * 0.5).clamp(0.0, 1.0);
            r = r * (1.0 - dot_a) + 52.0 * dot_a;
            g = g * (1.0 - dot_a) + 211.0 * dot_a;
            b = b * (1.0 - dot_a) + 153.0 * dot_a;

            rgba[idx] = r.round() as u8;
            rgba[idx + 1] = g.round() as u8;
            rgba[idx + 2] = b.round() as u8;
            rgba[idx + 3] = (cov * 255.0).round() as u8;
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
