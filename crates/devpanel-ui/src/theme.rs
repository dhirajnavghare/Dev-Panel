use devpanel_core::models::{LogStream, ServiceLifecycle, StyledSpan, ThemeMode};
use devpanel_core::system::SystemServiceState;
use egui::{Color32, CornerRadius, FontId, RichText, Stroke, TextFormat, Visuals, text::LayoutJob};

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg_canvas: Color32,
    pub bg_sidebar: Color32,
    pub bg_card: Color32,
    pub bg_input: Color32,
    pub bg_drawer: Color32,
    pub border: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub err: Color32,
    pub info: Color32,
}

impl Palette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        let dark = !matches!(mode, ThemeMode::Light);
        if dark {
            Self {
                dark: true,
                bg_canvas: Color32::from_rgb(20, 22, 27),
                bg_sidebar: Color32::from_rgb(25, 28, 35),
                bg_card: Color32::from_rgb(31, 35, 44),
                bg_input: Color32::from_rgb(24, 27, 34),
                bg_drawer: Color32::from_rgb(17, 19, 24),
                border: Color32::from_rgb(48, 54, 68),
                text_primary: Color32::from_rgb(236, 240, 246),
                text_secondary: Color32::from_rgb(178, 186, 200),
                text_muted: Color32::from_rgb(122, 132, 150),
                accent: Color32::from_rgb(77, 143, 255),
                accent_soft: Color32::from_rgba_unmultiplied(77, 143, 255, 36),
                ok: Color32::from_rgb(52, 211, 153),
                warn: Color32::from_rgb(251, 191, 36),
                err: Color32::from_rgb(248, 113, 113),
                info: Color32::from_rgb(56, 189, 248),
            }
        } else {
            Self {
                dark: false,
                bg_canvas: Color32::from_rgb(244, 246, 249),
                bg_sidebar: Color32::from_rgb(234, 237, 242),
                bg_card: Color32::from_rgb(255, 255, 255),
                bg_input: Color32::from_rgb(255, 255, 255),
                bg_drawer: Color32::from_rgb(24, 27, 34),
                border: Color32::from_rgb(214, 220, 230),
                text_primary: Color32::from_rgb(24, 28, 36),
                text_secondary: Color32::from_rgb(71, 80, 96),
                text_muted: Color32::from_rgb(112, 122, 138),
                accent: Color32::from_rgb(37, 99, 235),
                accent_soft: Color32::from_rgba_unmultiplied(37, 99, 235, 26),
                ok: Color32::from_rgb(16, 148, 102),
                warn: Color32::from_rgb(202, 122, 10),
                err: Color32::from_rgb(215, 58, 58),
                info: Color32::from_rgb(14, 132, 196),
            }
        }
    }

    pub fn lifecycle_color(&self, state: &ServiceLifecycle) -> Color32 {
        match state {
            ServiceLifecycle::Running => self.ok,
            ServiceLifecycle::Starting
            | ServiceLifecycle::WaitingForDependency
            | ServiceLifecycle::Stopping => self.warn,
            ServiceLifecycle::NeedsApproval => Color32::from_rgb(245, 158, 11),
            ServiceLifecycle::PortConflict => Color32::from_rgb(251, 146, 60),
            ServiceLifecycle::ExternalRunning => self.info,
            ServiceLifecycle::Crashed
            | ServiceLifecycle::Failed
            | ServiceLifecycle::BlockedByDependency => self.err,
            ServiceLifecycle::Stopped => self.text_muted,
        }
    }

    pub fn sys_state_color(&self, state: &SystemServiceState) -> Color32 {
        match state {
            SystemServiceState::Running => self.ok,
            SystemServiceState::LoadedIdle => self.info,
            SystemServiceState::Error => self.err,
            SystemServiceState::Stopped
            | SystemServiceState::NotInstalled
            | SystemServiceState::Unknown => self.text_muted,
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, p: &Palette) {
    let mut visuals = if p.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.window_fill = p.bg_card;
    visuals.panel_fill = p.bg_canvas;
    visuals.faint_bg_color = p.bg_input;
    visuals.extreme_bg_color = p.bg_input;
    visuals.override_text_color = Some(p.text_primary);
    visuals.widgets.noninteractive.bg_fill = p.bg_card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.inactive.bg_fill = if p.dark {
        Color32::from_rgb(42, 47, 58)
    } else {
        Color32::from_rgb(232, 236, 242)
    };
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);
    visuals.widgets.hovered.bg_fill = if p.dark {
        Color32::from_rgb(54, 61, 76)
    } else {
        Color32::from_rgb(219, 226, 236)
    };
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);
    visuals.widgets.active.bg_fill = p.accent;
    visuals.widgets.active.corner_radius = CornerRadius::same(7);
    visuals.selection.bg_fill = p.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0, p.accent);
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.window_stroke = Stroke::new(1.0, p.border);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.interact_size.y = 26.0;
    ctx.set_global_style(style);
}

pub fn card_frame(p: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.bg_card)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(14))
}

pub fn pill_badge(ui: &mut egui::Ui, label: &str, color: Color32) {
    let bg = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 34);
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 90),
        ))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.0).strong().color(color));
        });
}

pub fn status_dot(ui: &mut egui::Ui, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), size * 0.45, color);
}

/// Builds an ANSI-styled `LayoutJob` for log lines rendered on dark drawer backgrounds.
pub fn spans_to_layout_job(spans: &[StyledSpan], stream: LogStream, font_size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let default_fg = match stream {
        LogStream::Stderr => Color32::from_rgb(248, 165, 165),
        LogStream::System => Color32::from_rgb(138, 180, 248),
        LogStream::Stdout => Color32::from_rgb(220, 226, 236),
    };
    let font_id = FontId::monospace(font_size);

    for span in spans {
        let mut fg = span
            .fg
            .as_ref()
            .map(|c| Color32::from_rgb(c.r, c.g, c.b))
            .unwrap_or(default_fg);
        if span.dim {
            fg = fg.linear_multiply(0.65);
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
    if bytes == 0 {
        return "0 MB".into();
    }
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{mb:.0} MB")
    }
}
