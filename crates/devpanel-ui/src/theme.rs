use crate::design_system::{RADIUS_LG, RADIUS_SM, TEXT_BODY, TEXT_CAPTION, TEXT_MONO};
use devpanel_core::models::{LogStream, StyledSpan, ThemeMode};
use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextFormat,
    TextStyle, Visuals, text::LayoutJob,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg_canvas: Color32,
    pub bg_sidebar: Color32,
    pub bg_card: Color32,
    pub bg_elevated: Color32,
    pub bg_input: Color32,
    pub bg_drawer: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    /// Solid button fill color guaranteeing >= 4.5:1 contrast with white label text.
    pub accent_fill: Color32,
    pub accent_fill_hover: Color32,
    pub accent_soft: Color32,
    pub ok: Color32,
    pub warn: Color32,
    /// High-contrast orange/amber variant (used for PortConflict badges).
    pub warn_strong: Color32,
    pub err: Color32,
    pub info: Color32,
    // Always-dark log well tokens (ensure WCAG AA even when the app shell is Light Mode).
    pub drawer_fg: Color32,
    pub drawer_muted: Color32,
    pub drawer_border: Color32,
    pub drawer_input_bg: Color32,
    pub drawer_hover_bg: Color32,
    pub drawer_ok: Color32,
    pub drawer_err: Color32,
    pub drawer_info: Color32,
}

impl Palette {
    pub fn resolve(mode: ThemeMode, system_dark: bool) -> Self {
        let dark = match mode {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => system_dark,
        };
        Self::from_dark(dark)
    }

    pub fn from_dark(dark: bool) -> Self {
        if dark {
            Self {
                dark: true,
                bg_canvas: Color32::from_rgb(18, 20, 24),
                bg_sidebar: Color32::from_rgb(24, 27, 33),
                bg_card: Color32::from_rgb(30, 34, 42),
                bg_elevated: Color32::from_rgb(37, 42, 52),
                bg_input: Color32::from_rgb(22, 25, 31),
                bg_drawer: Color32::from_rgb(15, 17, 22),
                border: Color32::from_rgb(47, 53, 66),
                border_strong: Color32::from_rgb(63, 71, 88),
                text_primary: Color32::from_rgb(238, 241, 246),
                text_secondary: Color32::from_rgb(188, 197, 212),
                text_muted: Color32::from_rgb(152, 164, 184), // WCAG 2.2 AA (>= 4.5:1) on dark surfaces
                accent: Color32::from_rgb(96, 165, 250), // WCAG AA text/icon accent on dark cards
                accent_fill: Color32::from_rgb(37, 99, 235), // 5.17:1 with white button text
                accent_fill_hover: Color32::from_rgb(29, 78, 216), // 6.70:1 with white
                accent_soft: Color32::from_rgba_unmultiplied(59, 130, 246, 36),
                ok: Color32::from_rgb(52, 211, 153),
                warn: Color32::from_rgb(251, 191, 36),
                warn_strong: Color32::from_rgb(251, 146, 60),
                err: Color32::from_rgb(248, 113, 113),
                info: Color32::from_rgb(56, 189, 248),
                drawer_fg: Color32::from_rgb(226, 232, 240),
                drawer_muted: Color32::from_rgb(156, 169, 190),
                drawer_border: Color32::from_rgb(47, 54, 68),
                drawer_input_bg: Color32::from_rgb(11, 13, 18),
                drawer_hover_bg: Color32::from_rgb(42, 49, 64),
                drawer_ok: Color32::from_rgb(110, 231, 183),
                drawer_err: Color32::from_rgb(252, 165, 165),
                drawer_info: Color32::from_rgb(147, 197, 253),
            }
        } else {
            Self {
                dark: false,
                bg_canvas: Color32::from_rgb(245, 246, 248),
                bg_sidebar: Color32::from_rgb(235, 238, 242),
                bg_card: Color32::from_rgb(255, 255, 255),
                bg_elevated: Color32::from_rgb(240, 242, 246),
                bg_input: Color32::from_rgb(248, 249, 251),
                bg_drawer: Color32::from_rgb(22, 25, 32), // High-contrast dark well for ANSI logs
                border: Color32::from_rgb(215, 220, 229),
                border_strong: Color32::from_rgb(189, 197, 211),
                text_primary: Color32::from_rgb(23, 27, 34),
                text_secondary: Color32::from_rgb(63, 72, 90),
                text_muted: Color32::from_rgb(85, 95, 114), // WCAG 2.2 AA (>= 4.5:1) on light surfaces
                accent: Color32::from_rgb(29, 78, 216),     // WCAG AA everywhere incl. sidebar
                accent_fill: Color32::from_rgb(29, 78, 216), // 6.70:1 with white button text
                accent_fill_hover: Color32::from_rgb(23, 61, 175), // 8.70:1 with white
                accent_soft: Color32::from_rgba_unmultiplied(29, 78, 216, 22),
                ok: Color32::from_rgb(10, 112, 75),
                warn: Color32::from_rgb(146, 80, 6),
                warn_strong: Color32::from_rgb(154, 52, 18),
                err: Color32::from_rgb(185, 28, 28),
                info: Color32::from_rgb(7, 96, 158),
                drawer_fg: Color32::from_rgb(226, 232, 240),
                drawer_muted: Color32::from_rgb(156, 169, 190),
                drawer_border: Color32::from_rgb(47, 54, 68),
                drawer_input_bg: Color32::from_rgb(14, 17, 22),
                drawer_hover_bg: Color32::from_rgb(44, 52, 68),
                drawer_ok: Color32::from_rgb(110, 231, 183),
                drawer_err: Color32::from_rgb(252, 165, 165),
                drawer_info: Color32::from_rgb(147, 197, 253),
            }
        }
    }
}

/// Loads native macOS SF Pro (`SFNS.ttf`) and SF Mono (`SFNSMono.ttf`) dynamically at runtime
/// while preserving egui's bundled fonts as fallbacks for Unicode/symbol coverage.
/// Zero proprietary Apple font files are bundled or redistributed.
pub fn install_macos_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let sf_sans = [
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/HelveticaNeue.ttc",
    ];
    for path in sf_sans {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "macos_sans".to_owned(),
                Arc::new(FontData::from_owned(bytes)),
            );
            if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
                fam.insert(0, "macos_sans".to_owned());
            }
            break;
        }
    }

    let sf_mono = [
        "/System/Library/Fonts/SFNSMono.ttf",
        "/System/Library/Fonts/Menlo.ttc",
    ];
    for path in sf_mono {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "macos_mono".to_owned(),
                Arc::new(FontData::from_owned(bytes)),
            );
            if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
                fam.insert(0, "macos_mono".to_owned());
            }
            break;
        }
    }

    ctx.set_fonts(fonts);
}

pub fn apply_theme(ctx: &egui::Context, p: &Palette, mode: ThemeMode) {
    let mut visuals = if p.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.window_fill = p.bg_card;
    visuals.panel_fill = p.bg_canvas;
    visuals.faint_bg_color = p.bg_input;
    visuals.extreme_bg_color = p.bg_input;
    // Do NOT set global override_text_color: let each widget state use its own fg_stroke
    // so pressed blue buttons stay crisp white and dark wells/disabled buttons work cleanly.
    visuals.override_text_color = None;
    visuals.widgets.noninteractive.bg_fill = p.bg_card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.inactive.bg_fill = p.bg_elevated;
    visuals.widgets.inactive.weak_bg_fill = p.bg_elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_SM);
    let hover_fill = if p.dark {
        Color32::from_rgb(48, 55, 68)
    } else {
        Color32::from_rgb(228, 232, 240)
    };
    visuals.widgets.hovered.bg_fill = hover_fill;
    visuals.widgets.hovered.weak_bg_fill = hover_fill;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.border_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_SM);
    visuals.widgets.open.bg_fill = hover_fill;
    visuals.widgets.open.weak_bg_fill = hover_fill;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, p.accent);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.open.corner_radius = CornerRadius::same(RADIUS_SM);
    visuals.widgets.active.bg_fill = p.accent_fill;
    visuals.widgets.active.weak_bg_fill = p.accent_fill;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, p.accent_fill_hover);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_SM);
    visuals.selection.bg_fill = p.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0, p.accent);
    visuals.text_cursor.stroke = Stroke::new(1.5, p.accent);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_LG);
    visuals.window_stroke = Stroke::new(1.0, p.border_strong);
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if p.dark { 110 } else { 36 }),
    };
    visuals.window_shadow = egui::epaint::Shadow {
        offset: [0, 12],
        blur: 32,
        spread: 0,
        color: Color32::from_black_alpha(if p.dark { 140 } else { 44 }),
    };
    let egui_theme = if p.dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_theme(egui_theme);
    ctx.set_visuals_of(egui_theme, visuals);
    // Only pin NSWindow appearance when explicitly chosen; System mode must remain free
    // to track live macOS Light <-> Dark appearance changes without a feedback loop.
    match mode {
        ThemeMode::Dark => {
            ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Dark))
        }
        ThemeMode::Light => {
            ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Light))
        }
        ThemeMode::System => {}
    }

    let reduce_motion = macos_reduce_motion_enabled();
    ctx.all_styles_mut(|style| {
        if reduce_motion {
            style.animation_time = 0.0;
        }
        style.interaction.tooltip_delay = 0.45;
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size.y = 26.0;
        style.spacing.scroll = egui::style::ScrollStyle::floating();
        style.spacing.scroll.bar_width = 7.0;
        style.spacing.scroll.bar_inner_margin = 3.0;
        style.text_styles.insert(
            TextStyle::Body,
            FontId::new(TEXT_BODY, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(crate::design_system::TEXT_META, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(TEXT_MONO, FontFamily::Monospace),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(TEXT_CAPTION, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(crate::design_system::TEXT_TITLE, FontFamily::Proportional),
        );
    });
}

/// Builds an ANSI-styled `LayoutJob` for log lines rendered on high-contrast dark log surfaces.
pub fn spans_to_layout_job(spans: &[StyledSpan], stream: LogStream, font_size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let default_fg = match stream {
        LogStream::Stderr => Color32::from_rgb(252, 165, 165),
        LogStream::System => Color32::from_rgb(147, 197, 253),
        LogStream::Stdout => Color32::from_rgb(226, 232, 240),
    };
    let font_id = FontId::monospace(font_size);

    for span in spans {
        let mut fg = span
            .fg
            .as_ref()
            .map(|c| Color32::from_rgb(c.r, c.g, c.b))
            .unwrap_or(default_fg);
        if span.dim {
            fg = Color32::from_rgb(
                (fg.r() as f32 * 0.72 + 22.0 * 0.28) as u8,
                (fg.g() as f32 * 0.72 + 25.0 * 0.28) as u8,
                (fg.b() as f32 * 0.72 + 32.0 * 0.28) as u8,
            );
        }
        let bg = span
            .bg
            .as_ref()
            .map(|c| Color32::from_rgb(c.r, c.g, c.b))
            .unwrap_or(Color32::TRANSPARENT);
        let format = TextFormat {
            font_id: font_id.clone(),
            color: fg,
            background: bg,
            italics: span.italic,
            underline: if span.underline {
                Stroke::new(1.0, fg)
            } else {
                Stroke::NONE
            },
            ..Default::default()
        };
        job.append(&span.text, 0.0, format);
    }
    job
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    if bytes == 0 {
        return "0 B".into();
    }
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < MB {
        let kb = b / KB;
        if kb >= 100.0 {
            format!("{kb:.0} KB")
        } else {
            format!("{kb:.1} KB")
        }
    } else if b < GB {
        let mb = b / MB;
        if mb >= 10.0 || (mb - mb.round()).abs() < 0.05 {
            format!("{mb:.0} MB")
        } else {
            format!("{mb:.1} MB")
        }
    } else {
        format!("{:.1} GB", b / GB)
    }
}

/// Checks macOS Accessibility "Reduce Motion" preference once at runtime (non-intrusive read).
pub fn macos_reduce_motion_enabled() -> bool {
    static CACHED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CACHED.get_or_init(|| {
        #[cfg(target_os = "macos")]
        {
            if let Ok(out) = std::process::Command::new("/usr/bin/defaults")
                .args(["read", "com.apple.universalaccess", "reduceMotion"])
                .output()
                && out.status.success()
            {
                return String::from_utf8_lossy(&out.stdout).trim() == "1";
            }
        }
        false
    })
}
