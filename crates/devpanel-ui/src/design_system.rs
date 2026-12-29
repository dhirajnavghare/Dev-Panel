use crate::theme::Palette;
use devpanel_core::models::ServiceLifecycle;
use devpanel_core::system::SystemServiceState;
use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Margin, Rect, RichText,
    Sense, Stroke, StrokeKind, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use std::f32::consts::TAU;

// === Spacing Scale ===
pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 12.0;
pub const SPACE_LG: f32 = 16.0;
pub const SPACE_XL: f32 = 24.0;

// === Radius Scale ===
pub const RADIUS_SM: u8 = 7;
pub const RADIUS_MD: u8 = 10;
pub const RADIUS_LG: u8 = 12;
pub const RADIUS_PILL: u8 = 14;

// === Typography Scale ===
pub const TEXT_HERO: f32 = 24.0;
pub const TEXT_TITLE: f32 = 18.0;
pub const TEXT_SECTION: f32 = 14.5;
pub const TEXT_BODY: f32 = 13.0;
pub const TEXT_META: f32 = 12.0;
pub const TEXT_CAPTION: f32 = 11.0;
pub const TEXT_MONO: f32 = 12.0;

/// Crisp resolution-independent vector icons drawn with `egui::Painter`.
/// Ensures consistent macOS iconography with zero missing-glyph fallback issues.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Overview,
    Projects,
    Services,
    Ports,
    Activity,
    Settings,
    Search,
    Plus,
    Play,
    Stop,
    Restart,
    ExternalLink,
    Logs,
    Check,
    Alert,
    Shield,
    Folder,
    Copy,
    Refresh,
    Command,
    QrCode,
    Heart,
    Clock,
    Cpu,
    Wrench,
    Trash,
    Edit,
    Close,
    Pause,
    Dot,
    Ring,
    Info,
    Sparkle,
    Layers,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    File,
    Apps,
    HardDrive,
    Terminal,
    Sliders,
    Star,
    Sun,
    Moon,
    Monitor,
    ChevronRight,
}

/// Paints a crisp geometric vector icon inside `rect` using `color`.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let stroke = Stroke::new((s * 0.11).clamp(1.2, 2.0), color);
    let r = s * 0.38;

    match icon {
        Icon::Dot => {
            painter.circle_filled(c, s * 0.28, color);
        }
        Icon::Ring => {
            painter.circle_stroke(c, s * 0.27, stroke);
        }
        Icon::Overview => {
            // 2x2 rounded bento grid
            let g = s * 0.15;
            let cell = s * 0.26;
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let cr = Rect::from_center_size(pos2(c.x + dx * g, c.y + dy * g), vec2(cell, cell));
                painter.rect_stroke(cr, 2.5, stroke, StrokeKind::Inside);
            }
        }
        Icon::Projects => {
            // Code/package window representing a software project.
            let bx = Rect::from_center_size(c, vec2(s * 0.74, s * 0.62));
            painter.rect_stroke(bx, 2.5, stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    pos2(bx.left() + 1.0, bx.top() + s * 0.17),
                    pos2(bx.right() - 1.0, bx.top() + s * 0.17),
                ],
                stroke,
            );
            // Distinct `< >` brackets centered in lower pane.
            let cy = c.y + s * 0.08;
            painter.line_segment(
                [
                    pos2(c.x - s * 0.09, cy - s * 0.11),
                    pos2(c.x - s * 0.21, cy),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.21, cy),
                    pos2(c.x - s * 0.09, cy + s * 0.11),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + s * 0.09, cy - s * 0.11),
                    pos2(c.x + s * 0.21, cy),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + s * 0.21, cy),
                    pos2(c.x + s * 0.09, cy + s * 0.11),
                ],
                stroke,
            );
        }
        Icon::Folder => {
            // Single closed macOS folder silhouette (zero floating tab segments).
            let pts = [
                pos2(c.x - s * 0.36, c.y + s * 0.26),
                pos2(c.x - s * 0.36, c.y - s * 0.24),
                pos2(c.x - s * 0.09, c.y - s * 0.24),
                pos2(c.x, c.y - s * 0.13),
                pos2(c.x + s * 0.36, c.y - s * 0.13),
                pos2(c.x + s * 0.36, c.y + s * 0.26),
            ];
            for i in 0..pts.len() {
                painter.line_segment([pts[i], pts[(i + 1) % pts.len()]], stroke);
            }
        }
        Icon::Services => {
            for dy in [-s * 0.22, 0.0, s * 0.22] {
                painter.line_segment([pos2(c.x - r, c.y + dy), pos2(c.x + r, c.y + dy)], stroke);
            }
            painter.circle_filled(pos2(c.x - r * 0.55, c.y - s * 0.22), s * 0.075, color);
            painter.circle_filled(pos2(c.x + r * 0.35, c.y), s * 0.075, color);
            painter.circle_filled(pos2(c.x - r * 0.15, c.y + s * 0.22), s * 0.075, color);
        }
        Icon::Layers => {
            // Stacked workspace diamond sheets.
            let top = [
                pos2(c.x, c.y - s * 0.32),
                pos2(c.x + s * 0.34, c.y - s * 0.12),
                pos2(c.x, c.y + s * 0.06),
                pos2(c.x - s * 0.34, c.y - s * 0.12),
            ];
            for i in 0..4 {
                painter.line_segment([top[i], top[(i + 1) % 4]], stroke);
            }
            painter.line_segment(
                [
                    pos2(c.x - s * 0.34, c.y + s * 0.05),
                    pos2(c.x, c.y + s * 0.23),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x, c.y + s * 0.23),
                    pos2(c.x + s * 0.34, c.y + s * 0.05),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.34, c.y + s * 0.19),
                    pos2(c.x, c.y + s * 0.36),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x, c.y + s * 0.36),
                    pos2(c.x + s * 0.34, c.y + s * 0.19),
                ],
                stroke,
            );
        }
        Icon::Ports => {
            painter.circle_stroke(c, r, stroke);
            painter.circle_filled(c, s * 0.11, color);
            painter.line_segment([pos2(c.x - s * 0.45, c.y), pos2(c.x - r, c.y)], stroke);
            painter.line_segment([pos2(c.x + r, c.y), pos2(c.x + s * 0.45, c.y)], stroke);
        }
        Icon::Activity => {
            let pts = [
                pos2(c.x - r, c.y + s * 0.04),
                pos2(c.x - s * 0.16, c.y + s * 0.04),
                pos2(c.x - s * 0.04, c.y - s * 0.28),
                pos2(c.x + s * 0.10, c.y + s * 0.26),
                pos2(c.x + s * 0.22, c.y + s * 0.04),
                pos2(c.x + r, c.y + s * 0.04),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], stroke);
            }
        }
        Icon::Settings => {
            painter.circle_stroke(c, r * 0.85, stroke);
            painter.circle_stroke(c, r * 0.34, stroke);
            for i in 0..6 {
                let a = i as f32 * (TAU / 6.0);
                let p1 = pos2(c.x + a.cos() * r * 0.82, c.y + a.sin() * r * 0.82);
                let p2 = pos2(c.x + a.cos() * s * 0.44, c.y + a.sin() * s * 0.44);
                painter.line_segment([p1, p2], stroke);
            }
        }
        Icon::Search => {
            let cc = pos2(c.x - s * 0.07, c.y - s * 0.07);
            painter.circle_stroke(cc, s * 0.24, stroke);
            painter.line_segment(
                [
                    pos2(cc.x + s * 0.18, cc.y + s * 0.18),
                    pos2(c.x + s * 0.36, c.y + s * 0.36),
                ],
                stroke,
            );
        }
        Icon::Plus => {
            painter.line_segment(
                [pos2(c.x - r * 0.85, c.y), pos2(c.x + r * 0.85, c.y)],
                stroke,
            );
            painter.line_segment(
                [pos2(c.x, c.y - r * 0.85), pos2(c.x, c.y + r * 0.85)],
                stroke,
            );
        }
        Icon::Play => {
            let pts = vec![
                pos2(c.x - s * 0.22, c.y - s * 0.28),
                pos2(c.x + s * 0.30, c.y),
                pos2(c.x - s * 0.22, c.y + s * 0.28),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Stop => {
            let sq = Rect::from_center_size(c, vec2(s * 0.48, s * 0.48));
            painter.rect_filled(sq, 2.5, color);
        }
        Icon::Pause => {
            let b1 = Rect::from_center_size(pos2(c.x - s * 0.14, c.y), vec2(s * 0.14, s * 0.50));
            let b2 = Rect::from_center_size(pos2(c.x + s * 0.14, c.y), vec2(s * 0.14, s * 0.50));
            painter.rect_filled(b1, 1.5, color);
            painter.rect_filled(b2, 1.5, color);
        }
        Icon::Restart | Icon::Refresh => {
            let steps = 16;
            let pts: Vec<_> = (0..=steps)
                .map(|i| {
                    let t = i as f32 / steps as f32;
                    let a = -0.35 + t * (TAU * 0.78);
                    pos2(c.x + a.cos() * r * 0.86, c.y + a.sin() * r * 0.86)
                })
                .collect();
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], stroke);
            }
            if let Some(&end) = pts.last() {
                painter.line_segment([end, pos2(end.x - s * 0.16, end.y + s * 0.04)], stroke);
                painter.line_segment([end, pos2(end.x - s * 0.02, end.y - s * 0.17)], stroke);
            }
        }
        Icon::ExternalLink => {
            let bx = Rect::from_center_size(
                pos2(c.x - s * 0.05, c.y + s * 0.06),
                vec2(s * 0.54, s * 0.54),
            );
            painter.line_segment([bx.left_top(), bx.left_bottom()], stroke);
            painter.line_segment([bx.left_bottom(), bx.right_bottom()], stroke);
            painter.line_segment([bx.left_top(), pos2(bx.center().x, bx.top())], stroke);
            painter.line_segment([bx.right_bottom(), pos2(bx.right(), bx.center().y)], stroke);
            painter.line_segment(
                [
                    pos2(c.x - s * 0.02, c.y + s * 0.02),
                    pos2(c.x + s * 0.34, c.y - s * 0.34),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + s * 0.10, c.y - s * 0.34),
                    pos2(c.x + s * 0.34, c.y - s * 0.34),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + s * 0.34, c.y - s * 0.34),
                    pos2(c.x + s * 0.34, c.y - s * 0.10),
                ],
                stroke,
            );
        }
        Icon::Logs => {
            // Clean stacked log lines.
            for (dy, len) in [
                (-s * 0.22, 0.68),
                (-s * 0.07, 0.50),
                (s * 0.08, 0.62),
                (s * 0.23, 0.40),
            ] {
                painter.line_segment(
                    [
                        pos2(c.x - s * 0.34, c.y + dy),
                        pos2(c.x - s * 0.34 + s * len, c.y + dy),
                    ],
                    stroke,
                );
            }
        }
        Icon::Terminal => {
            let frame = Rect::from_center_size(c, vec2(s * 0.72, s * 0.62));
            painter.rect_stroke(frame, 2.5, stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    pos2(c.x - s * 0.22, c.y - s * 0.08),
                    pos2(c.x - s * 0.08, c.y + s * 0.04),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.08, c.y + s * 0.04),
                    pos2(c.x - s * 0.22, c.y + s * 0.14),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + s * 0.02, c.y + s * 0.14),
                    pos2(c.x + s * 0.22, c.y + s * 0.14),
                ],
                stroke,
            );
        }
        Icon::Check => {
            painter.line_segment(
                [
                    pos2(c.x - s * 0.26, c.y + s * 0.02),
                    pos2(c.x - s * 0.05, c.y + s * 0.23),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.05, c.y + s * 0.23),
                    pos2(c.x + s * 0.28, c.y - s * 0.20),
                ],
                stroke,
            );
        }
        Icon::Alert => {
            let pts = [
                pos2(c.x, c.y - s * 0.34),
                pos2(c.x + s * 0.34, c.y + s * 0.28),
                pos2(c.x - s * 0.34, c.y + s * 0.28),
            ];
            for i in 0..3 {
                painter.line_segment([pts[i], pts[(i + 1) % 3]], stroke);
            }
            painter.line_segment(
                [pos2(c.x, c.y - s * 0.10), pos2(c.x, c.y + s * 0.08)],
                stroke,
            );
            painter.circle_filled(pos2(c.x, c.y + s * 0.18), s * 0.055, color);
        }
        Icon::Shield => {
            let pts = [
                pos2(c.x, c.y - s * 0.36),
                pos2(c.x + s * 0.30, c.y - s * 0.20),
                pos2(c.x + s * 0.25, c.y + s * 0.10),
                pos2(c.x, c.y + s * 0.36),
                pos2(c.x - s * 0.25, c.y + s * 0.10),
                pos2(c.x - s * 0.30, c.y - s * 0.20),
            ];
            for i in 0..pts.len() {
                painter.line_segment([pts[i], pts[(i + 1) % pts.len()]], stroke);
            }
        }
        Icon::Copy => {
            let back = Rect::from_center_size(
                pos2(c.x + s * 0.08, c.y - s * 0.08),
                vec2(s * 0.44, s * 0.50),
            );
            let front = Rect::from_center_size(
                pos2(c.x - s * 0.08, c.y + s * 0.08),
                vec2(s * 0.44, s * 0.50),
            );
            painter.rect_stroke(back, 2.0, stroke, StrokeKind::Inside);
            painter.rect_stroke(front, 2.0, stroke, StrokeKind::Inside);
        }
        Icon::Command => {
            let box_r = Rect::from_center_size(c, vec2(s * 0.36, s * 0.36));
            painter.rect_stroke(box_r, 1.0, stroke, StrokeKind::Inside);
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                painter.circle_stroke(
                    pos2(c.x + dx * s * 0.22, c.y + dy * s * 0.22),
                    s * 0.12,
                    stroke,
                );
            }
        }
        Icon::QrCode => {
            let sz = s * 0.26;
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0)] {
                let cr = Rect::from_center_size(
                    pos2(c.x + dx * s * 0.19, c.y + dy * s * 0.19),
                    vec2(sz, sz),
                );
                painter.rect_stroke(cr, 1.5, stroke, StrokeKind::Inside);
            }
            painter.rect_filled(
                Rect::from_center_size(
                    pos2(c.x + s * 0.19, c.y + s * 0.19),
                    vec2(sz * 0.7, sz * 0.7),
                ),
                1.0,
                color,
            );
        }
        Icon::Heart => {
            // Crisp outline heart matching the rest of the stroke icon family.
            let pts = [
                pos2(c.x, c.y + s * 0.30),
                pos2(c.x - s * 0.30, c.y + s * 0.01),
                pos2(c.x - s * 0.32, c.y - s * 0.16),
                pos2(c.x - s * 0.20, c.y - s * 0.28),
                pos2(c.x - s * 0.08, c.y - s * 0.24),
                pos2(c.x, c.y - s * 0.12),
                pos2(c.x + s * 0.08, c.y - s * 0.24),
                pos2(c.x + s * 0.20, c.y - s * 0.28),
                pos2(c.x + s * 0.32, c.y - s * 0.16),
                pos2(c.x + s * 0.30, c.y + s * 0.01),
            ];
            for i in 0..pts.len() {
                painter.line_segment([pts[i], pts[(i + 1) % pts.len()]], stroke);
            }
        }
        Icon::Clock => {
            painter.circle_stroke(c, r, stroke);
            painter.line_segment([c, pos2(c.x, c.y - r * 0.56)], stroke);
            painter.line_segment([c, pos2(c.x + r * 0.45, c.y + r * 0.18)], stroke);
        }
        Icon::Cpu => {
            let core = Rect::from_center_size(c, vec2(s * 0.46, s * 0.46));
            painter.rect_stroke(core, 2.0, stroke, StrokeKind::Inside);
            for off in [-s * 0.12, s * 0.12] {
                painter.line_segment(
                    [
                        pos2(c.x + off, core.top() - s * 0.13),
                        pos2(c.x + off, core.top()),
                    ],
                    stroke,
                );
                painter.line_segment(
                    [
                        pos2(c.x + off, core.bottom()),
                        pos2(c.x + off, core.bottom() + s * 0.13),
                    ],
                    stroke,
                );
                painter.line_segment(
                    [
                        pos2(core.left() - s * 0.13, c.y + off),
                        pos2(core.left(), c.y + off),
                    ],
                    stroke,
                );
                painter.line_segment(
                    [
                        pos2(core.right(), c.y + off),
                        pos2(core.right() + s * 0.13, c.y + off),
                    ],
                    stroke,
                );
            }
        }
        Icon::Wrench => {
            painter.line_segment(
                [
                    pos2(c.x - r * 0.75, c.y + r * 0.75),
                    pos2(c.x + r * 0.5, c.y - r * 0.5),
                ],
                stroke,
            );
            painter.circle_stroke(pos2(c.x + r * 0.55, c.y - r * 0.55), s * 0.18, stroke);
        }
        Icon::Trash => {
            let body = Rect::from_center_size(pos2(c.x, c.y + s * 0.08), vec2(s * 0.48, s * 0.52));
            painter.rect_stroke(body, 2.0, stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    pos2(c.x - s * 0.34, c.y - s * 0.18),
                    pos2(c.x + s * 0.34, c.y - s * 0.18),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.14, c.y - s * 0.30),
                    pos2(c.x + s * 0.14, c.y - s * 0.30),
                ],
                stroke,
            );
        }
        Icon::Edit => {
            // Crisp diagonal pencil outline with nib.
            let pts = [
                pos2(c.x - s * 0.30, c.y + s * 0.30),
                pos2(c.x - s * 0.26, c.y + s * 0.10),
                pos2(c.x + s * 0.16, c.y - s * 0.32),
                pos2(c.x + s * 0.32, c.y - s * 0.16),
                pos2(c.x - s * 0.10, c.y + s * 0.26),
            ];
            for i in 0..pts.len() {
                painter.line_segment([pts[i], pts[(i + 1) % pts.len()]], stroke);
            }
        }
        Icon::Close => {
            painter.line_segment(
                [
                    pos2(c.x - r * 0.72, c.y - r * 0.72),
                    pos2(c.x + r * 0.72, c.y + r * 0.72),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + r * 0.72, c.y - r * 0.72),
                    pos2(c.x - r * 0.72, c.y + r * 0.72),
                ],
                stroke,
            );
        }
        Icon::Info => {
            painter.circle_stroke(c, r, stroke);
            painter.circle_filled(pos2(c.x, c.y - s * 0.17), s * 0.06, color);
            painter.line_segment(
                [pos2(c.x, c.y - s * 0.02), pos2(c.x, c.y + s * 0.22)],
                stroke,
            );
        }
        Icon::ArrowLeft => {
            painter.line_segment([pos2(c.x + r * 0.7, c.y), pos2(c.x - r * 0.7, c.y)], stroke);
            painter.line_segment(
                [
                    pos2(c.x - r * 0.7, c.y),
                    pos2(c.x - r * 0.05, c.y - r * 0.65),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - r * 0.7, c.y),
                    pos2(c.x - r * 0.05, c.y + r * 0.65),
                ],
                stroke,
            );
        }
        Icon::ArrowRight => {
            painter.line_segment([pos2(c.x - r * 0.7, c.y), pos2(c.x + r * 0.7, c.y)], stroke);
            painter.line_segment(
                [
                    pos2(c.x + r * 0.7, c.y),
                    pos2(c.x + r * 0.05, c.y - r * 0.65),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + r * 0.7, c.y),
                    pos2(c.x + r * 0.05, c.y + r * 0.65),
                ],
                stroke,
            );
        }
        Icon::ArrowUp => {
            painter.line_segment([pos2(c.x, c.y + r * 0.7), pos2(c.x, c.y - r * 0.7)], stroke);
            painter.line_segment(
                [
                    pos2(c.x, c.y - r * 0.7),
                    pos2(c.x - r * 0.65, c.y - r * 0.05),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x, c.y - r * 0.7),
                    pos2(c.x + r * 0.65, c.y - r * 0.05),
                ],
                stroke,
            );
        }
        Icon::Sparkle => {
            let pts = [
                pos2(c.x, c.y - s * 0.36),
                pos2(c.x + s * 0.10, c.y - s * 0.10),
                pos2(c.x + s * 0.36, c.y),
                pos2(c.x + s * 0.10, c.y + s * 0.10),
                pos2(c.x, c.y + s * 0.36),
                pos2(c.x - s * 0.10, c.y + s * 0.10),
                pos2(c.x - s * 0.36, c.y),
                pos2(c.x - s * 0.10, c.y - s * 0.10),
            ];
            for i in 0..pts.len() {
                painter.line_segment([pts[i], pts[(i + 1) % pts.len()]], stroke);
            }
        }
        Icon::File => {
            // Document outline with folded top-right corner.
            let pts = [
                pos2(c.x - s * 0.26, c.y - s * 0.34),
                pos2(c.x + s * 0.08, c.y - s * 0.34),
                pos2(c.x + s * 0.26, c.y - s * 0.16),
                pos2(c.x + s * 0.26, c.y + s * 0.34),
                pos2(c.x - s * 0.26, c.y + s * 0.34),
            ];
            for i in 0..pts.len() {
                painter.line_segment([pts[i], pts[(i + 1) % pts.len()]], stroke);
            }
            painter.line_segment(
                [
                    pos2(c.x + s * 0.08, c.y - s * 0.34),
                    pos2(c.x + s * 0.08, c.y - s * 0.16),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + s * 0.08, c.y - s * 0.16),
                    pos2(c.x + s * 0.26, c.y - s * 0.16),
                ],
                stroke,
            );
        }
        Icon::Apps => {
            // 3x3 rounded app-grid launcher icon (distinct from Overview 2x2).
            let dot_r = (s * 0.075).max(1.2);
            let step = s * 0.24;
            for gx in [-1.0_f32, 0.0, 1.0] {
                for gy in [-1.0_f32, 0.0, 1.0] {
                    painter.circle_filled(pos2(c.x + gx * step, c.y + gy * step), dot_r, color);
                }
            }
        }
        Icon::HardDrive => {
            let body = Rect::from_center_size(c, vec2(s * 0.72, s * 0.44));
            painter.rect_stroke(body, 2.5, stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    pos2(body.left() + s * 0.10, c.y + s * 0.05),
                    pos2(body.right() - s * 0.26, c.y + s * 0.05),
                ],
                stroke,
            );
            painter.circle_filled(
                pos2(body.right() - s * 0.12, c.y + s * 0.05),
                s * 0.055,
                color,
            );
        }
        Icon::Sliders => {
            for (dy, knob_x) in [(-s * 0.22, -0.14), (0.0, 0.16), (s * 0.22, -0.04)] {
                painter.line_segment([pos2(c.x - r, c.y + dy), pos2(c.x + r, c.y + dy)], stroke);
                painter.circle_filled(pos2(c.x + s * knob_x, c.y + dy), s * 0.085, color);
            }
        }
        Icon::Star => {
            let mut pts = Vec::with_capacity(10);
            for i in 0..10 {
                let a = -std::f32::consts::FRAC_PI_2 + i as f32 * (TAU / 10.0);
                let rad = if i % 2 == 0 { s * 0.36 } else { s * 0.16 };
                pts.push(pos2(c.x + a.cos() * rad, c.y + a.sin() * rad));
            }
            for i in 0..10 {
                painter.line_segment([pts[i], pts[(i + 1) % 10]], stroke);
            }
        }
        Icon::Sun => {
            painter.circle_stroke(c, s * 0.17, stroke);
            for i in 0..8 {
                let a = i as f32 * (TAU / 8.0);
                painter.line_segment(
                    [
                        pos2(c.x + a.cos() * s * 0.27, c.y + a.sin() * s * 0.27),
                        pos2(c.x + a.cos() * s * 0.38, c.y + a.sin() * s * 0.38),
                    ],
                    stroke,
                );
            }
        }
        Icon::Moon => {
            let steps = 14;
            let pts: Vec<_> = (0..=steps)
                .map(|i| {
                    let t = i as f32 / steps as f32;
                    let a = 0.65 + t * (TAU * 0.68);
                    pos2(c.x + a.cos() * s * 0.31, c.y + a.sin() * s * 0.31)
                })
                .collect();
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], stroke);
            }
            if let (Some(&first), Some(&last)) = (pts.first(), pts.last()) {
                let mid = pos2(c.x + s * 0.06, c.y - s * 0.04);
                painter.line_segment([last, mid], stroke);
                painter.line_segment([mid, first], stroke);
            }
        }
        Icon::Monitor => {
            let screen =
                Rect::from_center_size(pos2(c.x, c.y - s * 0.07), vec2(s * 0.72, s * 0.48));
            painter.rect_stroke(screen, 2.0, stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    pos2(c.x, screen.bottom()),
                    pos2(c.x, screen.bottom() + s * 0.14),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.20, screen.bottom() + s * 0.14),
                    pos2(c.x + s * 0.20, screen.bottom() + s * 0.14),
                ],
                stroke,
            );
        }
        Icon::ChevronRight => {
            painter.line_segment(
                [
                    pos2(c.x - s * 0.12, c.y - s * 0.24),
                    pos2(c.x + s * 0.14, c.y),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + s * 0.14, c.y),
                    pos2(c.x - s * 0.12, c.y + s * 0.24),
                ],
                stroke,
            );
        }
    }
}

pub fn draw_icon(ui: &mut Ui, icon: Icon, size: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint_icon(ui.painter(), rect, icon, color);
}

// === Surface Containers ===

pub fn card(p: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.bg_card)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::same(SPACE_LG as i8))
}

pub fn subtle_panel(p: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.bg_input)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(RADIUS_SM))
        .inner_margin(Margin::same(SPACE_MD as i8))
}

// === Navigation Item ===

pub fn nav_item(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    label: &str,
    selected: bool,
    badge: Option<&str>,
    badge_color: Option<Color32>,
) -> egui::Response {
    let width = ui.available_width();
    let height = 27.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, label));

    let fill = if selected {
        p.accent_soft
    } else if resp.hovered() {
        p.bg_elevated
    } else {
        Color32::TRANSPARENT
    };
    let fg = if selected {
        p.accent
    } else if resp.hovered() {
        p.text_primary
    } else {
        p.text_secondary
    };
    let text_color = if selected { p.text_primary } else { fg };

    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_SM), fill);
    if selected {
        // Subtle leading accent indicator bar (macOS source-list refinement).
        let bar = Rect::from_min_size(
            pos2(rect.left() + 2.0, rect.center().y - 8.0),
            vec2(3.0, 16.0),
        );
        ui.painter().rect_filled(bar, 2.0, p.accent);
    }

    let icon_rect =
        Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(15.0, 15.0));
    paint_icon(ui.painter(), icon_rect, icon, fg);

    let font = FontId::new(TEXT_BODY, FontFamily::Proportional);
    ui.painter().text(
        pos2(rect.left() + 34.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        text_color,
    );

    if let Some(b_text) = badge {
        let b_col = badge_color.unwrap_or(p.text_muted);
        let galley = ui.painter().layout_no_wrap(
            b_text.to_string(),
            FontId::new(TEXT_CAPTION, FontFamily::Proportional),
            b_col,
        );
        let bw = (galley.size().x + 12.0).max(20.0);
        let b_rect = Rect::from_center_size(
            pos2(rect.right() - 8.0 - bw * 0.5, rect.center().y),
            vec2(bw, 18.0),
        );
        ui.painter().rect_filled(
            b_rect,
            CornerRadius::same(9),
            Color32::from_rgba_unmultiplied(b_col.r(), b_col.g(), b_col.b(), 30),
        );
        ui.painter().galley(
            pos2(
                b_rect.center().x - galley.size().x * 0.5,
                b_rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            b_col,
        );
    }

    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_SM),
            Stroke::new(2.0, p.accent),
            StrokeKind::Inside,
        );
    }

    resp
}

// === Buttons ===

pub fn primary_button(ui: &mut Ui, p: &Palette, icon: Option<Icon>, label: &str) -> egui::Response {
    let hover = Color32::from_rgb(
        p.accent_fill.r().saturating_add(14),
        p.accent_fill.g().saturating_add(14),
        p.accent_fill.b().saturating_add(14),
    );
    styled_button(ui, icon, label, p.accent_fill, hover, Color32::WHITE, None)
}

pub fn secondary_button(
    ui: &mut Ui,
    p: &Palette,
    icon: Option<Icon>,
    label: &str,
) -> egui::Response {
    styled_button(
        ui,
        icon,
        label,
        p.bg_elevated,
        p.border_strong,
        p.text_primary,
        Some(p.border),
    )
}

pub fn danger_button(ui: &mut Ui, p: &Palette, icon: Option<Icon>, label: &str) -> egui::Response {
    let bg = Color32::from_rgba_unmultiplied(p.err.r(), p.err.g(), p.err.b(), 28);
    let hover = Color32::from_rgba_unmultiplied(p.err.r(), p.err.g(), p.err.b(), 48);
    styled_button(
        ui,
        icon,
        label,
        bg,
        hover,
        p.err,
        Some(p.err.linear_multiply(0.5)),
    )
}

pub fn icon_button(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    tooltip: &str,
    tint: Option<Color32>,
) -> egui::Response {
    let enabled = ui.is_enabled();
    let size = vec2(28.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, tooltip));
    if enabled && resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), p.bg_elevated);
    }
    if enabled && resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_SM),
            Stroke::new(2.0, p.accent),
            StrokeKind::Inside,
        );
    }
    let base_col = tint.unwrap_or(if enabled && resp.hovered() {
        p.text_primary
    } else {
        p.text_secondary
    });
    let col = if enabled {
        base_col
    } else {
        base_col.linear_multiply(0.38)
    };
    paint_icon(
        ui.painter(),
        Rect::from_center_size(rect.center(), vec2(14.5, 14.5)),
        icon,
        col,
    );
    resp.on_hover_text(tooltip)
}

fn styled_button(
    ui: &mut Ui,
    icon: Option<Icon>,
    label: &str,
    fill: Color32,
    hover_fill: Color32,
    text_color: Color32,
    border: Option<Color32>,
) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        FontId::new(TEXT_META, FontFamily::Proportional),
        text_color,
    );
    let icon_w = if icon.is_some() { 18.0 } else { 0.0 };
    let w = (galley.size().x + icon_w + 22.0).max(52.0);
    let h = 28.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));

    let bg = if !enabled {
        fill.linear_multiply(0.45)
    } else if resp.is_pointer_button_down_on() {
        hover_fill.linear_multiply(0.88)
    } else if resp.hovered() {
        hover_fill
    } else {
        fill
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_SM), bg);
    if enabled && resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_SM),
            Stroke::new(2.0, Color32::from_rgb(96, 165, 250)),
            StrokeKind::Outside,
        );
    } else if let Some(bc) = border {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_SM),
            Stroke::new(1.0, bc),
            StrokeKind::Inside,
        );
    }

    let mut x = rect.center().x - (galley.size().x + icon_w) * 0.5;
    if let Some(ic) = icon {
        let ir = Rect::from_center_size(pos2(x + 6.5, rect.center().y), vec2(13.0, 13.0));
        paint_icon(ui.painter(), ir, ic, text_color);
        x += icon_w;
    }
    ui.painter().galley(
        pos2(x, rect.center().y - galley.size().y * 0.5),
        galley,
        text_color,
    );
    resp
}

// === Status Indicators (NEVER color-only: icon + label) ===

pub fn lifecycle_badge_info(
    state: &ServiceLifecycle,
    p: &Palette,
) -> (Icon, &'static str, Color32) {
    match state {
        ServiceLifecycle::Running => (Icon::Dot, "Running", p.ok),
        ServiceLifecycle::Starting => (Icon::Clock, "Starting", p.warn),
        ServiceLifecycle::WaitingForDependency => (Icon::Clock, "Waiting", p.warn),
        ServiceLifecycle::Stopping => (Icon::Clock, "Stopping", p.warn),
        ServiceLifecycle::Stopped => (Icon::Ring, "Stopped", p.text_muted),
        ServiceLifecycle::Crashed => (Icon::Alert, "Failed (Crashed)", p.err),
        ServiceLifecycle::Failed => (Icon::Alert, "Failed", p.err),
        ServiceLifecycle::BlockedByDependency => (Icon::Alert, "Blocked", p.err),
        ServiceLifecycle::NeedsApproval => (Icon::Shield, "Review Required", p.warn),
        ServiceLifecycle::PortConflict => (
            Icon::Alert,
            "Port Conflict",
            Color32::from_rgb(249, 115, 22),
        ),
        ServiceLifecycle::ExternalRunning => (Icon::ExternalLink, "Running Externally", p.info),
    }
}

pub fn sys_badge_info(state: &SystemServiceState, p: &Palette) -> (Icon, &'static str, Color32) {
    match state {
        SystemServiceState::Running => (Icon::Dot, "Running", p.ok),
        SystemServiceState::LoadedIdle => (Icon::Clock, "Idle (Loaded)", p.info),
        SystemServiceState::Stopped => (Icon::Ring, "Stopped", p.text_muted),
        SystemServiceState::NotInstalled => (Icon::Info, "Not Installed", p.text_muted),
        SystemServiceState::Error => (Icon::Alert, "Failed", p.err),
        SystemServiceState::Unknown => (Icon::Info, "Unknown", p.text_muted),
    }
}

pub fn status_badge(ui: &mut Ui, icon: Icon, label: &str, color: Color32) {
    let bg = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 28);
    let border = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 82);
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(RADIUS_PILL))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                draw_icon(ui, icon, 11.0, color);
                ui.label(
                    RichText::new(label)
                        .size(TEXT_CAPTION)
                        .strong()
                        .color(color),
                );
            });
        });
}

pub fn kbd_chip(ui: &mut Ui, p: &Palette, keys: &str) {
    egui::Frame::new()
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0, p.border_strong))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new(keys)
                    .size(TEXT_CAPTION)
                    .monospace()
                    .color(p.text_secondary),
            );
        });
}

// === Segmented Tabs ===

pub fn segmented_tabs<T: Copy + PartialEq>(
    ui: &mut Ui,
    p: &Palette,
    current: &mut T,
    items: &[(T, Icon, &str)],
) -> bool {
    let mut changed = false;
    egui::Frame::new()
        .fill(p.bg_input)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(RADIUS_SM + 1))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for &(val, icon, label) in items {
                    let active = *current == val;
                    let galley = ui.painter().layout_no_wrap(
                        label.to_string(),
                        FontId::new(TEXT_META, FontFamily::Proportional),
                        if active {
                            p.text_primary
                        } else {
                            p.text_secondary
                        },
                    );
                    let w = galley.size().x + 34.0;
                    let (rect, resp) = ui.allocate_exact_size(vec2(w, 24.0), Sense::click());
                    resp.widget_info(|| {
                        WidgetInfo::selected(WidgetType::SelectableLabel, true, active, label)
                    });
                    if active {
                        ui.painter()
                            .rect_filled(rect, CornerRadius::same(5), p.bg_card);
                        ui.painter().rect_stroke(
                            rect,
                            CornerRadius::same(5),
                            Stroke::new(1.0, p.border),
                            StrokeKind::Inside,
                        );
                    } else if resp.hovered() {
                        ui.painter()
                            .rect_filled(rect, CornerRadius::same(5), p.bg_elevated);
                    }
                    let fg = if active {
                        p.text_primary
                    } else {
                        p.text_secondary
                    };
                    paint_icon(
                        ui.painter(),
                        Rect::from_center_size(
                            pos2(rect.left() + 13.0, rect.center().y),
                            vec2(12.5, 12.5),
                        ),
                        icon,
                        if active { p.accent } else { fg },
                    );
                    ui.painter().galley(
                        pos2(rect.left() + 24.0, rect.center().y - galley.size().y * 0.5),
                        galley,
                        fg,
                    );
                    if resp.clicked() && !active {
                        *current = val;
                        changed = true;
                    }
                }
            });
        });
    changed
}

// === Metric Tile (Overview KPI — concise, purposeful) ===

pub fn metric_tile(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    label: &str,
    value: &str,
    subtitle: &str,
    accent: Color32,
) {
    card(p).show(ui, |ui| {
        ui.set_min_height(96.0);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                ui.painter().rect_filled(
                    ir,
                    CornerRadius::same(7),
                    Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 28),
                );
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(ir.center(), vec2(14.0, 14.0)),
                    icon,
                    accent,
                );
                ui.add(
                    egui::Label::new(RichText::new(label).size(TEXT_META).color(p.text_muted))
                        .truncate(),
                );
            });
            ui.add_space(SPACE_SM);
            ui.add(
                egui::Label::new(
                    RichText::new(value)
                        .size(21.0)
                        .strong()
                        .color(p.text_primary),
                )
                .truncate(),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(subtitle)
                        .size(TEXT_CAPTION)
                        .color(p.text_secondary),
                )
                .truncate(),
            );
        });
    });
}

// === Section Header ===

pub fn section_header(ui: &mut Ui, p: &Palette, title: &str, subtitle: Option<&str>) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(
            RichText::new(title)
                .size(TEXT_SECTION)
                .strong()
                .color(p.text_primary),
        );
        if let Some(sub) = subtitle {
            ui.label(RichText::new(sub).size(TEXT_META).color(p.text_muted));
        }
    });
}

// === Empty State ===

pub fn empty_state(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    title: &str,
    description: &str,
    accent: Color32,
    actions: impl FnOnce(&mut Ui),
) {
    card(p).show(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(SPACE_XL);
            let (ir, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
            ui.painter().rect_filled(
                ir,
                CornerRadius::same(14),
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 26),
            );
            paint_icon(
                ui.painter(),
                Rect::from_center_size(ir.center(), vec2(26.0, 26.0)),
                icon,
                accent,
            );
            ui.add_space(SPACE_MD);
            ui.label(
                RichText::new(title)
                    .size(TEXT_TITLE)
                    .strong()
                    .color(p.text_primary),
            );
            ui.add_space(SPACE_XS);
            ui.label(
                RichText::new(description)
                    .size(TEXT_BODY)
                    .color(p.text_secondary),
            );
            ui.add_space(SPACE_LG);
            let row_id = ui.id().with(title).with("empty_actions_w");
            let prev_w = ui
                .ctx()
                .data(|d| d.get_temp::<f32>(row_id))
                .unwrap_or(320.0);
            let pad = ((ui.available_width() - prev_w) * 0.5).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                let inner = ui.horizontal(|ui| actions(ui)).response;
                ui.ctx()
                    .data_mut(|d| d.insert_temp(row_id, inner.rect.width()));
            });
            ui.add_space(SPACE_XL);
        });
    });
}

// === Friendly Error Banner (What happened / Why / What to do next + collapsible details) ===

pub fn error_banner(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    why: &str,
    next_step: &str,
    technical_details: Option<&str>,
    salt: &str,
) {
    let tint = p.err;
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(
            tint.r(),
            tint.g(),
            tint.b(),
            20,
        ))
        .stroke(Stroke::new(1.0, tint.linear_multiply(0.6)))
        .corner_radius(CornerRadius::same(RADIUS_SM))
        .inner_margin(Margin::same(SPACE_MD as i8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                draw_icon(ui, Icon::Alert, 15.0, tint);
                ui.label(RichText::new(title).size(TEXT_BODY).strong().color(tint));
            });
            ui.label(RichText::new(why).size(TEXT_META).color(p.text_secondary));
            ui.label(
                RichText::new(format!("Next step: {next_step}"))
                    .size(TEXT_META)
                    .color(p.ok),
            );
            if let Some(raw) = technical_details
                && !raw.trim().is_empty()
            {
                egui::CollapsingHeader::new(
                    RichText::new("Technical details")
                        .size(TEXT_CAPTION)
                        .color(p.text_muted),
                )
                .id_salt(salt)
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(raw)
                            .monospace()
                            .size(TEXT_CAPTION)
                            .color(p.text_secondary),
                    );
                });
            }
        });
}

// === Search Field ===

pub fn search_field(ui: &mut Ui, p: &Palette, value: &mut String, hint: &str, width: f32) {
    egui::Frame::new()
        .fill(p.bg_input)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(RADIUS_SM))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                draw_icon(ui, Icon::Search, 13.0, p.text_muted);
                ui.add(
                    egui::TextEdit::singleline(value)
                        .hint_text(hint)
                        .frame(egui::Frame::NONE)
                        .desired_width(width),
                );
                if !value.is_empty()
                    && ui
                        .add(egui::Button::new(RichText::new("×").size(13.0)).frame(false))
                        .on_hover_text("Clear search")
                        .clicked()
                {
                    value.clear();
                }
            });
        });
}

// === Form Row (Label + helper description on left, control on right) ===

pub fn form_row(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    description: &str,
    control: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.set_max_width(420.0);
            ui.label(
                RichText::new(label)
                    .size(TEXT_BODY)
                    .strong()
                    .color(p.text_primary),
            );
            ui.label(
                RichText::new(description)
                    .size(TEXT_META)
                    .color(p.text_muted),
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
}

pub fn format_duration(started_at: chrono::DateTime<chrono::Utc>) -> String {
    let secs = chrono::Utc::now()
        .signed_duration_since(started_at)
        .num_seconds()
        .max(0);
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m {}s", secs / 60, secs % 60)
    } else {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    }
}

pub fn time_greeting() -> &'static str {
    let hour = chrono::Local::now()
        .format("%H")
        .to_string()
        .parse::<u32>()
        .unwrap_or(12);
    match hour {
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        18..=22 => "Good evening",
        _ => "Welcome back",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Palette, format_bytes};
    use devpanel_core::models::ThemeMode;

    #[test]
    fn palette_resolves_system_light_and_dark() {
        assert!(Palette::resolve(ThemeMode::Dark, false).dark);
        assert!(!Palette::resolve(ThemeMode::Light, true).dark);
        assert!(Palette::resolve(ThemeMode::System, true).dark);
        assert!(!Palette::resolve(ThemeMode::System, false).dark);
    }

    #[test]
    fn lifecycle_and_system_badges_have_non_empty_labels() {
        let p = Palette::from_dark(true);
        let states = [
            ServiceLifecycle::Running,
            ServiceLifecycle::Starting,
            ServiceLifecycle::WaitingForDependency,
            ServiceLifecycle::Stopping,
            ServiceLifecycle::Stopped,
            ServiceLifecycle::Crashed,
            ServiceLifecycle::Failed,
            ServiceLifecycle::BlockedByDependency,
            ServiceLifecycle::NeedsApproval,
            ServiceLifecycle::PortConflict,
            ServiceLifecycle::ExternalRunning,
        ];
        for s in states {
            let (_, label, _) = lifecycle_badge_info(&s, &p);
            assert!(!label.is_empty());
        }
        let sys_states = [
            SystemServiceState::Running,
            SystemServiceState::LoadedIdle,
            SystemServiceState::Stopped,
            SystemServiceState::NotInstalled,
            SystemServiceState::Error,
            SystemServiceState::Unknown,
        ];
        for s in sys_states {
            let (_, label, _) = sys_badge_info(&s, &p);
            assert!(!label.is_empty());
        }
    }

    #[test]
    fn duration_and_bytes_format_cleanly() {
        let now = chrono::Utc::now();
        assert!(format_duration(now - chrono::Duration::seconds(12)).ends_with('s'));
        assert!(format_duration(now - chrono::Duration::seconds(125)).contains("m "));
        assert!(format_duration(now - chrono::Duration::seconds(3725)).contains("h "));
        assert_eq!(format_bytes(0), "0 MB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5 MB");
        assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "2.0 GB");
        assert!(!time_greeting().is_empty());
    }

    fn relative_lum(c: Color32) -> f64 {
        let ch = |v: u8| {
            let s = v as f64 / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
    }

    fn contrast_ratio(a: Color32, b: Color32) -> f64 {
        let (la, lb) = (relative_lum(a), relative_lum(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn dark_and_light_palettes_meet_wcag_aa_contrast() {
        for dark in [true, false] {
            let p = Palette::from_dark(dark);
            for fg in [
                p.text_primary,
                p.text_secondary,
                p.text_muted,
                p.accent,
                p.ok,
                p.warn,
                p.err,
                p.info,
            ] {
                for bg in [p.bg_card, p.bg_canvas, p.bg_sidebar] {
                    assert!(
                        contrast_ratio(fg, bg) >= 4.5,
                        "contrast failure (dark={dark}): {fg:?} on {bg:?} = {:.2}",
                        contrast_ratio(fg, bg)
                    );
                }
            }
            assert!(contrast_ratio(Color32::WHITE, p.accent_fill) >= 4.5);
        }
    }

    #[test]
    fn all_vector_icons_paint_non_empty_geometry() {
        let icons = [
            Icon::Overview,
            Icon::Projects,
            Icon::Services,
            Icon::Ports,
            Icon::Activity,
            Icon::Settings,
            Icon::Search,
            Icon::Plus,
            Icon::Play,
            Icon::Stop,
            Icon::Restart,
            Icon::ExternalLink,
            Icon::Logs,
            Icon::Check,
            Icon::Alert,
            Icon::Shield,
            Icon::Folder,
            Icon::Copy,
            Icon::Refresh,
            Icon::Command,
            Icon::QrCode,
            Icon::Heart,
            Icon::Clock,
            Icon::Cpu,
            Icon::Wrench,
            Icon::Trash,
            Icon::Edit,
            Icon::Close,
            Icon::Pause,
            Icon::Dot,
            Icon::Ring,
            Icon::Info,
            Icon::Sparkle,
            Icon::Layers,
            Icon::ArrowLeft,
            Icon::ArrowRight,
            Icon::ArrowUp,
            Icon::File,
            Icon::Apps,
            Icon::HardDrive,
            Icon::Terminal,
            Icon::Sliders,
            Icon::Star,
            Icon::Sun,
            Icon::Moon,
            Icon::Monitor,
            Icon::ChevronRight,
        ];
        let ctx = egui::Context::default();
        for ic in icons {
            let full = ctx.run_ui(egui::RawInput::default(), |ui| {
                let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(16.0, 16.0));
                paint_icon(ui.painter(), rect, ic, Color32::WHITE);
            });
            assert!(!full.shapes.is_empty(), "icon {ic:?} painted zero shapes");
        }
    }
}
