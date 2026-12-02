use eframe::egui;

use crate::ui::theme::M3Palette;

pub fn paint_brand_symbol(painter: &egui::Painter, rect: egui::Rect, palette: &M3Palette) {
    let side = rect.width().min(rect.height());
    let scale = side / 256.0;
    let origin = rect.center() - egui::vec2(side * 0.5, side * 0.5);

    let draw_part = |x: f32, y: f32, w: f32, h: f32, rx: f32, color: egui::Color32| {
        let part_rect = egui::Rect::from_min_size(
            origin + egui::vec2(x * scale, y * scale),
            egui::vec2(w * scale, h * scale),
        );
        painter.rect_filled(part_rect, rx * scale, color);
    };

    // 3 pads (on_surface)
    draw_part(24.0, 24.0, 94.0, 94.0, 22.0, palette.on_surface);
    draw_part(24.0, 138.0, 94.0, 94.0, 22.0, palette.on_surface);
    draw_part(138.0, 138.0, 94.0, 94.0, 22.0, palette.on_surface);

    // 3 waveform bars (primary)
    draw_part(138.0, 48.0, 22.0, 48.0, 11.0, palette.primary);
    draw_part(174.0, 22.0, 22.0, 98.0, 11.0, palette.primary);
    draw_part(210.0, 38.0, 22.0, 66.0, 11.0, palette.primary);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Square,
    Pencil,
    X,
    Search,
    Plus,
    ChevronDown,
    Mic,
    MicOff,
    Sun,
    Moon,
    Monitor,
    SlidersHorizontal,
    RefreshCw,
    VolumeX,
}

fn map_pt(rect: egui::Rect, x: f32, y: f32) -> egui::Pos2 {
    egui::pos2(
        rect.left() + (x / 24.0) * rect.width(),
        rect.top() + (y / 24.0) * rect.height(),
    )
}

fn stroke_polyline(
    painter: &egui::Painter,
    rect: egui::Rect,
    pts: &[(f32, f32)],
    closed: bool,
    stroke: egui::Stroke,
) {
    let Some(&(fx, fy)) = pts.first() else {
        return;
    };
    let first = map_pt(rect, fx, fy);
    let mut prev = first;
    for &(x, y) in &pts[1..] {
        let next = map_pt(rect, x, y);
        painter.line_segment([prev, next], stroke);
        prev = next;
    }
    if closed && pts.len() > 2 {
        painter.line_segment([prev, first], stroke);
    }
}

pub fn paint_icon(painter: &egui::Painter, rect: egui::Rect, icon: Icon, color: egui::Color32) {
    let w = (rect.width().min(rect.height()) / 24.0 * 1.9).max(1.35);
    let stroke = egui::Stroke::new(w, color);

    match icon {
        Icon::Play => {
            stroke_polyline(
                painter,
                rect,
                &[(6.0, 4.0), (20.0, 12.0), (6.0, 20.0)],
                true,
                stroke,
            );
        }
        Icon::Pause => {
            for x in [7.5, 14.5] {
                let r = egui::Rect::from_min_max(map_pt(rect, x, 4.5), map_pt(rect, x + 2.5, 19.5));
                painter.rect_stroke(r, 1.0, stroke, egui::StrokeKind::Middle);
            }
        }
        Icon::Square => {
            let r = egui::Rect::from_min_max(map_pt(rect, 5.0, 5.0), map_pt(rect, 19.0, 19.0));
            painter.rect_stroke(r, 2.0, stroke, egui::StrokeKind::Middle);
        }
        Icon::Pencil => {
            stroke_polyline(
                painter,
                rect,
                &[
                    (17.0, 3.0),
                    (21.0, 7.0),
                    (7.5, 20.5),
                    (3.0, 21.0),
                    (3.5, 16.5),
                ],
                true,
                stroke,
            );
            painter.line_segment([map_pt(rect, 14.5, 5.5), map_pt(rect, 18.5, 9.5)], stroke);
        }
        Icon::X => {
            painter.line_segment([map_pt(rect, 6.0, 6.0), map_pt(rect, 18.0, 18.0)], stroke);
            painter.line_segment([map_pt(rect, 18.0, 6.0), map_pt(rect, 6.0, 18.0)], stroke);
        }
        Icon::Search => {
            let center = map_pt(rect, 11.0, 11.0);
            let r = (7.0 / 24.0) * rect.width().min(rect.height());
            painter.circle_stroke(center, r, stroke);
            painter.line_segment([map_pt(rect, 20.0, 20.0), map_pt(rect, 16.0, 16.0)], stroke);
        }
        Icon::Plus => {
            painter.line_segment([map_pt(rect, 12.0, 5.0), map_pt(rect, 12.0, 19.0)], stroke);
            painter.line_segment([map_pt(rect, 5.0, 12.0), map_pt(rect, 19.0, 12.0)], stroke);
        }
        Icon::ChevronDown => {
            stroke_polyline(
                painter,
                rect,
                &[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)],
                false,
                stroke,
            );
        }
        Icon::Mic => {
            let body = egui::Rect::from_min_max(map_pt(rect, 9.0, 3.0), map_pt(rect, 15.0, 13.0));
            painter.rect_stroke(body, rect.width() * 0.125, stroke, egui::StrokeKind::Middle);
            stroke_polyline(
                painter,
                rect,
                &[
                    (5.5, 11.0),
                    (6.5, 15.0),
                    (9.0, 17.5),
                    (12.0, 18.0),
                    (15.0, 17.5),
                    (17.5, 15.0),
                    (18.5, 11.0),
                ],
                false,
                stroke,
            );
            painter.line_segment([map_pt(rect, 12.0, 18.0), map_pt(rect, 12.0, 21.5)], stroke);
            painter.line_segment([map_pt(rect, 8.5, 21.5), map_pt(rect, 15.5, 21.5)], stroke);
        }
        Icon::MicOff => {
            paint_icon(painter, rect, Icon::Mic, color);
            painter.line_segment([map_pt(rect, 4.0, 4.0), map_pt(rect, 20.0, 20.0)], stroke);
        }
        Icon::Sun => {
            let center = map_pt(rect, 12.0, 12.0);
            let r = (4.0 / 24.0) * rect.width().min(rect.height());
            painter.circle_stroke(center, r, stroke);
            for (x1, y1, x2, y2) in [
                (12.0, 2.5, 12.0, 5.0),
                (12.0, 19.0, 12.0, 21.5),
                (2.5, 12.0, 5.0, 12.0),
                (19.0, 12.0, 21.5, 12.0),
                (5.2, 5.2, 7.0, 7.0),
                (17.0, 17.0, 18.8, 18.8),
                (5.2, 18.8, 7.0, 17.0),
                (17.0, 7.0, 18.8, 5.2),
            ] {
                painter.line_segment([map_pt(rect, x1, y1), map_pt(rect, x2, y2)], stroke);
            }
        }
        Icon::Moon => {
            stroke_polyline(
                painter,
                rect,
                &[
                    (13.5, 3.5),
                    (9.5, 6.0),
                    (7.5, 10.5),
                    (8.5, 15.5),
                    (12.5, 19.0),
                    (18.0, 19.5),
                    (20.5, 16.5),
                    (15.5, 16.0),
                    (12.0, 12.5),
                    (11.5, 8.0),
                ],
                true,
                stroke,
            );
        }
        Icon::Monitor => {
            let screen = egui::Rect::from_min_max(map_pt(rect, 3.0, 4.0), map_pt(rect, 21.0, 16.0));
            painter.rect_stroke(screen, 2.0, stroke, egui::StrokeKind::Middle);
            painter.line_segment([map_pt(rect, 12.0, 16.0), map_pt(rect, 12.0, 20.0)], stroke);
            painter.line_segment([map_pt(rect, 8.0, 20.0), map_pt(rect, 16.0, 20.0)], stroke);
        }
        Icon::SlidersHorizontal => {
            for (y, kx) in [(6.0, 9.0), (12.0, 15.0), (18.0, 10.0)] {
                painter.line_segment([map_pt(rect, 3.5, y), map_pt(rect, kx - 2.0, y)], stroke);
                painter.line_segment([map_pt(rect, kx + 2.0, y), map_pt(rect, 20.5, y)], stroke);
                painter.line_segment(
                    [map_pt(rect, kx, y - 2.5), map_pt(rect, kx, y + 2.5)],
                    stroke,
                );
            }
        }
        Icon::RefreshCw => {
            stroke_polyline(
                painter,
                rect,
                &[
                    (20.0, 10.0),
                    (18.0, 6.0),
                    (13.0, 4.5),
                    (7.5, 6.0),
                    (4.5, 10.5),
                    (5.0, 16.0),
                    (9.0, 19.5),
                    (15.0, 19.5),
                    (19.0, 16.5),
                ],
                false,
                stroke,
            );
            stroke_polyline(
                painter,
                rect,
                &[(16.5, 10.0), (20.5, 10.0), (20.5, 6.0)],
                false,
                stroke,
            );
        }
        Icon::VolumeX => {
            stroke_polyline(
                painter,
                rect,
                &[
                    (3.5, 9.5),
                    (7.5, 9.5),
                    (12.0, 5.5),
                    (12.0, 18.5),
                    (7.5, 14.5),
                    (3.5, 14.5),
                ],
                true,
                stroke,
            );
            painter.line_segment([map_pt(rect, 16.0, 9.5), map_pt(rect, 21.0, 14.5)], stroke);
            painter.line_segment([map_pt(rect, 21.0, 9.5), map_pt(rect, 16.0, 14.5)], stroke);
        }
    }
}

pub fn icon_pill_button(
    ui: &mut egui::Ui,
    icon: Icon,
    icon_size: f32,
    button_size: egui::Vec2,
    fill: egui::Color32,
    fg: egui::Color32,
    stroke: egui::Stroke,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(button_size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let active_fill = if resp.hovered() {
            fill.gamma_multiply(1.12)
        } else {
            fill
        };
        let active_stroke = if resp.hovered() && stroke == egui::Stroke::NONE {
            egui::Stroke::new(1.0, fg.gamma_multiply(0.35))
        } else {
            stroke
        };
        ui.painter().rect(
            rect,
            rect.height() * 0.5,
            active_fill,
            active_stroke,
            egui::StrokeKind::Inside,
        );
        let icon_rect =
            egui::Rect::from_center_size(rect.center(), egui::vec2(icon_size, icon_size));
        paint_icon(ui.painter(), icon_rect, icon, fg);
    }
    resp
}

#[allow(clippy::too_many_arguments)]
pub fn icon_text_pill_button(
    ui: &mut egui::Ui,
    leading: Option<Icon>,
    text: &str,
    trailing: Option<Icon>,
    text_size: f32,
    strong: bool,
    fill: egui::Color32,
    fg: egui::Color32,
    stroke: egui::Stroke,
) -> egui::Response {
    icon_text_pill_button_sized(
        ui, leading, text, trailing, text_size, strong, fill, fg, stroke, 28.0,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn icon_text_pill_button_sized(
    ui: &mut egui::Ui,
    leading: Option<Icon>,
    text: &str,
    trailing: Option<Icon>,
    text_size: f32,
    _strong: bool,
    fill: egui::Color32,
    fg: egui::Color32,
    stroke: egui::Stroke,
    height: f32,
) -> egui::Response {
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_string(), egui::FontId::proportional(text_size), fg);
    let icon_sz = 13.0_f32;
    let gap = 5.0_f32;
    let pad_x = 12.0_f32;
    let text_w = galley.size().x;
    let mut w = pad_x * 2.0 + text_w;
    if leading.is_some() {
        w += icon_sz + gap;
    }
    if trailing.is_some() {
        w += icon_sz + gap;
    }

    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, height), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let active_fill = if resp.hovered() {
            fill.gamma_multiply(1.08)
        } else {
            fill
        };
        ui.painter().rect(
            rect,
            rect.height() * 0.5,
            active_fill,
            stroke,
            egui::StrokeKind::Inside,
        );

        let mut x = rect.left() + pad_x;
        if let Some(ic) = leading {
            let ic_rect = egui::Rect::from_center_size(
                egui::pos2(x + icon_sz * 0.5, rect.center().y),
                egui::vec2(icon_sz, icon_sz),
            );
            paint_icon(ui.painter(), ic_rect, ic, fg);
            x += icon_sz + gap;
        }
        let text_pos = egui::pos2(x, rect.center().y - galley.size().y * 0.5);
        ui.painter().galley(text_pos, galley, fg);
        x += text_w + gap;
        if let Some(ic) = trailing {
            let ic_rect = egui::Rect::from_center_size(
                egui::pos2(x + icon_sz * 0.5, rect.center().y),
                egui::vec2(icon_sz, icon_sz),
            );
            paint_icon(ui.painter(), ic_rect, ic, fg);
        }
    }
    resp
}
