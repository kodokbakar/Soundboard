use eframe::egui;

use crate::model::ThemeMode;

pub const SHAPE_MD: u8 = 12;
pub const SHAPE_LG: u8 = 16;
pub const SHAPE_PAD_IDLE: u8 = 20;
pub const SHAPE_XL: u8 = 28;
pub const SHAPE_PILL: u8 = 255;

pub const TYPE_HEADLINE_SM: f32 = 20.0;
pub const TYPE_TITLE_LG: f32 = 16.0;
pub const TYPE_TITLE_MD: f32 = 15.0;
pub const TYPE_BODY_MD: f32 = 13.0;
pub const TYPE_BODY_SM: f32 = 11.5;
pub const TYPE_LABEL_LG: f32 = 13.0;
pub const TYPE_LABEL_SM: f32 = 11.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct M3Palette {
    pub is_dark: bool,
    pub primary: egui::Color32,
    pub on_primary: egui::Color32,
    pub primary_container: egui::Color32,
    pub on_primary_container: egui::Color32,
    pub secondary: egui::Color32,
    pub on_secondary: egui::Color32,
    pub secondary_container: egui::Color32,
    pub on_secondary_container: egui::Color32,
    pub tertiary: egui::Color32,
    pub on_tertiary: egui::Color32,
    pub tertiary_container: egui::Color32,
    pub on_tertiary_container: egui::Color32,
    pub positive_container: egui::Color32,
    pub on_positive_container: egui::Color32,
    pub error: egui::Color32,
    pub on_error: egui::Color32,
    pub error_container: egui::Color32,
    pub on_error_container: egui::Color32,
    pub warning: egui::Color32,
    pub on_warning: egui::Color32,
    pub warning_container: egui::Color32,
    pub on_warning_container: egui::Color32,
    pub surface: egui::Color32,
    pub on_surface: egui::Color32,
    pub surface_variant: egui::Color32,
    pub on_surface_variant: egui::Color32,
    pub surface_container_lowest: egui::Color32,
    pub surface_container_low: egui::Color32,
    pub surface_container: egui::Color32,
    pub surface_container_high: egui::Color32,
    pub surface_container_highest: egui::Color32,
    pub outline: egui::Color32,
    pub outline_variant: egui::Color32,
    pub inverse_surface: egui::Color32,
    pub inverse_on_surface: egui::Color32,
    pub inverse_primary: egui::Color32,
    pub scrim: egui::Color32,
    pub shadow: egui::Color32,
}

pub const DARK_PALETTE: M3Palette = M3Palette {
    is_dark: true,
    primary: egui::Color32::from_rgb(0x63, 0xD6, 0xCB),
    on_primary: egui::Color32::from_rgb(0x00, 0x37, 0x33),
    primary_container: egui::Color32::from_rgb(0x00, 0x50, 0x4A),
    on_primary_container: egui::Color32::from_rgb(0x8A, 0xF3, 0xE7),
    secondary: egui::Color32::from_rgb(0xB0, 0xCC, 0xC8),
    on_secondary: egui::Color32::from_rgb(0x1B, 0x35, 0x32),
    secondary_container: egui::Color32::from_rgb(0x32, 0x4B, 0x48),
    on_secondary_container: egui::Color32::from_rgb(0xCC, 0xE8, 0xE4),
    tertiary: egui::Color32::from_rgb(0xAE, 0xC9, 0xE6),
    on_tertiary: egui::Color32::from_rgb(0x16, 0x33, 0x49),
    tertiary_container: egui::Color32::from_rgb(0x2E, 0x49, 0x61),
    on_tertiary_container: egui::Color32::from_rgb(0xCE, 0xE5, 0xFF),
    positive_container: egui::Color32::from_rgb(0x13, 0x4D, 0x3D),
    on_positive_container: egui::Color32::from_rgb(0xA6, 0xF4, 0xD6),
    error: egui::Color32::from_rgb(0xFF, 0xB4, 0xAB),
    on_error: egui::Color32::from_rgb(0x69, 0x00, 0x05),
    error_container: egui::Color32::from_rgb(0x93, 0x00, 0x0A),
    on_error_container: egui::Color32::from_rgb(0xFF, 0xDA, 0xD6),
    warning: egui::Color32::from_rgb(0xF5, 0xC4, 0x51),
    on_warning: egui::Color32::from_rgb(0x3E, 0x2E, 0x00),
    warning_container: egui::Color32::from_rgb(0x59, 0x43, 0x00),
    on_warning_container: egui::Color32::from_rgb(0xFF, 0xE0, 0x8E),
    surface: egui::Color32::from_rgb(0x0E, 0x15, 0x14),
    on_surface: egui::Color32::from_rgb(0xDF, 0xE3, 0xE2),
    surface_variant: egui::Color32::from_rgb(0x3F, 0x49, 0x47),
    on_surface_variant: egui::Color32::from_rgb(0xBE, 0xC9, 0xC6),
    surface_container_lowest: egui::Color32::from_rgb(0x0A, 0x0F, 0x0F),
    surface_container_low: egui::Color32::from_rgb(0x17, 0x1D, 0x1C),
    surface_container: egui::Color32::from_rgb(0x1B, 0x21, 0x20),
    surface_container_high: egui::Color32::from_rgb(0x25, 0x2B, 0x2A),
    surface_container_highest: egui::Color32::from_rgb(0x30, 0x36, 0x35),
    outline: egui::Color32::from_rgb(0x89, 0x93, 0x91),
    outline_variant: egui::Color32::from_rgb(0x3F, 0x49, 0x47),
    inverse_surface: egui::Color32::from_rgb(0xDF, 0xE3, 0xE2),
    inverse_on_surface: egui::Color32::from_rgb(0x2C, 0x31, 0x30),
    inverse_primary: egui::Color32::from_rgb(0x00, 0x6A, 0x62),
    scrim: egui::Color32::BLACK,
    shadow: egui::Color32::BLACK,
};

pub const LIGHT_PALETTE: M3Palette = M3Palette {
    is_dark: false,
    primary: egui::Color32::from_rgb(0x00, 0x6A, 0x62),
    on_primary: egui::Color32::WHITE,
    primary_container: egui::Color32::from_rgb(0x8A, 0xF3, 0xE7),
    on_primary_container: egui::Color32::from_rgb(0x00, 0x20, 0x1D),
    secondary: egui::Color32::from_rgb(0x4A, 0x63, 0x60),
    on_secondary: egui::Color32::WHITE,
    secondary_container: egui::Color32::from_rgb(0xCC, 0xE8, 0xE4),
    on_secondary_container: egui::Color32::from_rgb(0x05, 0x20, 0x1D),
    tertiary: egui::Color32::from_rgb(0x46, 0x61, 0x7A),
    on_tertiary: egui::Color32::WHITE,
    tertiary_container: egui::Color32::from_rgb(0xCE, 0xE5, 0xFF),
    on_tertiary_container: egui::Color32::from_rgb(0x00, 0x1D, 0x32),
    positive_container: egui::Color32::from_rgb(0xBE, 0xEF, 0xD8),
    on_positive_container: egui::Color32::from_rgb(0x06, 0x37, 0x26),
    error: egui::Color32::from_rgb(0xBA, 0x1A, 0x1A),
    on_error: egui::Color32::WHITE,
    error_container: egui::Color32::from_rgb(0xFF, 0xDA, 0xD6),
    on_error_container: egui::Color32::from_rgb(0x41, 0x00, 0x02),
    warning: egui::Color32::from_rgb(0x78, 0x59, 0x00),
    on_warning: egui::Color32::WHITE,
    warning_container: egui::Color32::from_rgb(0xFF, 0xE0, 0x8E),
    on_warning_container: egui::Color32::from_rgb(0x25, 0x1A, 0x00),
    surface: egui::Color32::from_rgb(0xF4, 0xFB, 0xF9),
    on_surface: egui::Color32::from_rgb(0x16, 0x1D, 0x1C),
    surface_variant: egui::Color32::from_rgb(0xDA, 0xE5, 0xE2),
    on_surface_variant: egui::Color32::from_rgb(0x3F, 0x49, 0x47),
    surface_container_lowest: egui::Color32::WHITE,
    surface_container_low: egui::Color32::from_rgb(0xEE, 0xF5, 0xF3),
    surface_container: egui::Color32::from_rgb(0xE9, 0xEF, 0xED),
    surface_container_high: egui::Color32::from_rgb(0xE3, 0xEA, 0xE8),
    surface_container_highest: egui::Color32::from_rgb(0xDD, 0xE4, 0xE2),
    outline: egui::Color32::from_rgb(0x6F, 0x79, 0x77),
    outline_variant: egui::Color32::from_rgb(0xBE, 0xC9, 0xC6),
    inverse_surface: egui::Color32::from_rgb(0x2B, 0x32, 0x30),
    inverse_on_surface: egui::Color32::from_rgb(0xEC, 0xF2, 0xF0),
    inverse_primary: egui::Color32::from_rgb(0x63, 0xD6, 0xCB),
    scrim: egui::Color32::BLACK,
    shadow: egui::Color32::BLACK,
};

pub fn palette_for_mode(ctx: &egui::Context, mode: ThemeMode) -> M3Palette {
    let is_dark = match mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => ctx.theme() == egui::Theme::Dark,
    };
    if is_dark { DARK_PALETTE } else { LIGHT_PALETTE }
}

pub(in crate::ui) struct CachedThemeState {
    mode: ThemeMode,
    palette: M3Palette,
    style: std::sync::Arc<egui::Style>,
}

pub(in crate::ui) fn apply_m3_theme_cached(
    ctx: &egui::Context,
    mode: ThemeMode,
    cache: &mut Option<CachedThemeState>,
) -> M3Palette {
    let resolved_is_dark = match mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => ctx.theme() == egui::Theme::Dark,
    };
    let active_theme = if resolved_is_dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    if let Some(cached) = cache.as_ref()
        && cached.mode == mode
        && cached.palette.is_dark == resolved_is_dark
        && std::sync::Arc::ptr_eq(&ctx.style_of(active_theme), &cached.style)
    {
        return cached.palette;
    }

    let palette = apply_m3_theme(ctx, mode);
    let applied_theme = if palette.is_dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    *cache = Some(CachedThemeState {
        mode,
        palette,
        style: ctx.style_of(applied_theme),
    });
    palette
}

pub fn apply_m3_theme(ctx: &egui::Context, mode: ThemeMode) -> M3Palette {
    let pref = match mode {
        ThemeMode::System => egui::ThemePreference::System,
        ThemeMode::Dark => egui::ThemePreference::Dark,
        ThemeMode::Light => egui::ThemePreference::Light,
    };
    ctx.set_theme(pref);

    let palette = palette_for_mode(ctx, mode);
    let active_theme = if palette.is_dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    let mut style = (*ctx.style_of(active_theme)).clone();
    let mut visuals = if palette.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.panel_fill = palette.surface;
    visuals.window_fill = palette.surface_container_high;
    visuals.window_stroke = egui::Stroke::new(1.0, palette.outline_variant);
    visuals.window_corner_radius = egui::CornerRadius::same(SHAPE_XL);
    visuals.window_shadow = egui::Shadow::NONE;
    visuals.popup_shadow = egui::Shadow::NONE;
    visuals.extreme_bg_color = palette.surface_container_lowest;
    visuals.faint_bg_color = palette.surface_container_low;
    visuals.code_bg_color = palette.surface_container;
    visuals.hyperlink_color = palette.primary;
    visuals.warn_fg_color = palette.warning;
    visuals.error_fg_color = palette.error;

    visuals.selection.bg_fill = palette.primary_container;
    visuals.selection.stroke = egui::Stroke::new(1.0, palette.primary);

    visuals.widgets.noninteractive.bg_fill = palette.surface_container_low;
    visuals.widgets.noninteractive.weak_bg_fill = palette.surface_container;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, palette.outline_variant);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, palette.on_surface);
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(SHAPE_MD);

    visuals.widgets.inactive.bg_fill = palette.surface_container_high;
    visuals.widgets.inactive.weak_bg_fill = palette.surface_container;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, palette.outline_variant);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, palette.on_surface);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(SHAPE_LG);

    visuals.widgets.hovered.bg_fill = palette.surface_container_highest;
    visuals.widgets.hovered.weak_bg_fill = palette.surface_container_high;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, palette.primary);
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.5, palette.on_surface);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(SHAPE_LG);

    visuals.widgets.active.bg_fill = palette.primary_container;
    visuals.widgets.active.weak_bg_fill = palette.primary_container;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.5, palette.primary);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.5, palette.on_primary_container);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(SHAPE_MD);

    visuals.widgets.open.bg_fill = palette.secondary_container;
    visuals.widgets.open.weak_bg_fill = palette.secondary_container;
    visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0, palette.primary);
    visuals.widgets.open.fg_stroke = egui::Stroke::new(1.0, palette.on_secondary_container);
    visuals.widgets.open.corner_radius = egui::CornerRadius::same(SHAPE_LG);

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size.y = 28.0;

    ctx.set_style_of(active_theme, style);
    palette
}

fn srgb_to_linear(c: u8) -> f32 {
    let v = f32::from(c) / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub fn relative_luminance(color: egui::Color32) -> f32 {
    0.2126 * srgb_to_linear(color.r())
        + 0.7152 * srgb_to_linear(color.g())
        + 0.0722 * srgb_to_linear(color.b())
}

pub fn auto_contrast_on_color(bg: egui::Color32) -> egui::Color32 {
    if relative_luminance(bg) > 0.179 {
        egui::Color32::from_rgb(0x11, 0x16, 0x15)
    } else {
        egui::Color32::from_rgb(0xF6, 0xFA, 0xF9)
    }
}

pub fn auto_contrast_chip_bg(bg: egui::Color32) -> egui::Color32 {
    if relative_luminance(bg) > 0.179 {
        egui::Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 0x1F)
    } else {
        egui::Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x24)
    }
}

pub fn pill_button_sized(
    ui: &mut egui::Ui,
    text: impl Into<egui::RichText>,
    min_size: egui::Vec2,
    fill: egui::Color32,
    fg: egui::Color32,
    stroke: egui::Stroke,
) -> egui::Response {
    ui.add(
        egui::Button::new(text.into().color(fg))
            .min_size(min_size)
            .fill(fill)
            .stroke(stroke)
            .corner_radius(egui::CornerRadius::same(SHAPE_PILL)),
    )
}

pub fn pill_button(
    ui: &mut egui::Ui,
    text: impl Into<egui::RichText>,
    fill: egui::Color32,
    fg: egui::Color32,
    stroke: egui::Stroke,
) -> egui::Response {
    pill_button_sized(ui, text, egui::vec2(0.0, 32.0), fill, fg, stroke)
}

pub fn section_card_frame(palette: &M3Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(palette.surface_container)
        .stroke(egui::Stroke::new(1.0, palette.outline_variant))
        .corner_radius(egui::CornerRadius::same(SHAPE_LG))
        .inner_margin(egui::Margin::same(12))
}

pub fn modal_frame(palette: &M3Palette) -> egui::Frame {
    egui::Frame::window(&egui::Style::default())
        .fill(palette.surface_container_high)
        .stroke(egui::Stroke::new(1.0, palette.outline_variant))
        .corner_radius(egui::CornerRadius::same(SHAPE_XL))
        .inner_margin(egui::Margin::same(16))
        .shadow(egui::Shadow::NONE)
}

pub fn overline_label(ui: &mut egui::Ui, text: &str, palette: &M3Palette) {
    ui.label(
        egui::RichText::new(text)
            .size(10.5)
            .monospace()
            .strong()
            .color(palette.on_surface_variant),
    );
}

pub fn m3_switch(ui: &mut egui::Ui, checked: &mut bool, palette: &M3Palette) -> egui::Response {
    let desired_size = egui::vec2(44.0, 24.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, egui::Sense::click());
    if response.clicked() {
        *checked = !*checked;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, *checked);
        let radius = rect.height() * 0.5;
        let track_fill = if *checked {
            palette.primary
        } else {
            palette.surface_container_highest
        };
        let track_stroke = if *checked {
            egui::Stroke::NONE
        } else {
            egui::Stroke::new(1.5, palette.outline)
        };
        ui.painter().rect(
            rect,
            radius,
            track_fill,
            track_stroke,
            egui::StrokeKind::Inside,
        );

        let thumb_radius = egui::lerp(7.0..=9.0, how_on);
        let center_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
        let thumb_fill = if *checked {
            palette.on_primary
        } else {
            palette.outline
        };
        ui.painter().circle_filled(
            egui::pos2(center_x, rect.center().y),
            thumb_radius,
            thumb_fill,
        );
    }
    response
}

pub fn m3_capsule_slider(
    ui: &mut egui::Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    width: f32,
    height: f32,
    palette: &M3Palette,
) -> egui::Response {
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(f32::EPSILON);
    let desired_size = egui::vec2(width, height);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, egui::Sense::click_and_drag());

    if let Some(pos) = response.interact_pointer_pos()
        && (response.dragged() || response.clicked())
    {
        let t = ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
        let next = (min + t * span).clamp(min, max);
        if (next - *value).abs() > f32::EPSILON {
            *value = next;
            response.mark_changed();
        }
    }

    if response.hovered() {
        let scroll_y = ui.ctx().input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() > 0.0 {
            let step = (scroll_y / 120.0) * 0.05 * span;
            let next = (*value + step).clamp(min, max);
            if (next - *value).abs() > f32::EPSILON {
                *value = next;
                response.mark_changed();
            }
        }
    }

    if ui.is_rect_visible(rect) {
        let t = ((*value - min) / span).clamp(0.0, 1.0);
        let outer_radius = rect.height() * 0.5;
        let outer_stroke = if response.hovered() || response.dragged() {
            egui::Stroke::new(1.5, palette.primary)
        } else {
            egui::Stroke::new(1.0, palette.outline_variant)
        };
        ui.painter().rect(
            rect,
            outer_radius,
            palette.surface_container_highest,
            outer_stroke,
            egui::StrokeKind::Inside,
        );

        let inset = if rect.height() >= 30.0 {
            4.0
        } else {
            ((rect.height() - 16.0).max(4.0)) * 0.5
        };
        let inner_max_rect = rect.shrink(inset);
        let inner_w = (inner_max_rect.width() * t).max(if t > 0.0 {
            inner_max_rect.height()
        } else {
            0.0
        });
        if inner_w > 0.5 {
            let fill_rect = egui::Rect::from_min_size(
                inner_max_rect.min,
                egui::vec2(inner_w.min(inner_max_rect.width()), inner_max_rect.height()),
            );
            ui.painter()
                .rect_filled(fill_rect, fill_rect.height() * 0.5, palette.primary);
        }

        let pct = ((*value / max.max(f32::EPSILON)) * 100.0).round() as u32;
        let text = format!("{pct}%");
        let inside = inner_w >= 40.0;
        let text_color = if inside {
            palette.on_primary
        } else {
            palette.on_surface
        };
        let text_pos = if inside {
            egui::pos2(inner_max_rect.left() + inner_w - 8.0, rect.center().y)
        } else {
            egui::pos2(rect.right() - 10.0, rect.center().y)
        };
        let font_size = if rect.height() >= 30.0 { 11.5 } else { 10.5 };
        ui.painter().text(
            text_pos,
            egui::Align2::RIGHT_CENTER,
            text,
            egui::FontId::monospace(font_size),
            text_color,
        );
    }

    response
}

pub fn hotkey_recorder(
    ui: &mut egui::Ui,
    id: egui::Id,
    shortcut_text: &str,
    listening: bool,
    width: f32,
    palette: &M3Palette,
) -> egui::Response {
    let desired_size = egui::vec2(width.max(110.0), 32.0);
    let (rect, _) = ui.allocate_exact_size(desired_size, egui::Sense::hover());
    let response = ui
        .interact(rect, id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);

    if ui.is_rect_visible(rect) {
        let radius = rect.height() * 0.5;
        let (fill, stroke, fg, label, font) = if listening {
            (
                palette.primary_container,
                egui::Stroke::new(1.5, palette.primary),
                palette.on_primary_container,
                "Press any key... (Esc to cancel)",
                egui::FontId::proportional(TYPE_LABEL_LG),
            )
        } else {
            let fill = if response.hovered() {
                palette.surface_container_high
            } else {
                palette.surface_container_lowest
            };
            let stroke = egui::Stroke::new(
                1.0,
                if response.hovered() {
                    palette.primary
                } else {
                    palette.outline_variant
                },
            );
            if !shortcut_text.is_empty() {
                (
                    fill,
                    stroke,
                    palette.on_surface,
                    shortcut_text,
                    egui::FontId::monospace(12.5),
                )
            } else {
                (
                    fill,
                    stroke,
                    palette.on_surface_variant,
                    "Click to record...",
                    egui::FontId::proportional(TYPE_LABEL_LG),
                )
            }
        };

        ui.painter()
            .rect(rect, radius, fill, stroke, egui::StrokeKind::Inside);

        let clip = rect
            .shrink2(egui::vec2(12.0, 2.0))
            .intersect(ui.clip_rect());
        let galley = ui.painter().layout_no_wrap(label.to_string(), font, fg);
        let text_pos = egui::pos2(rect.left() + 12.0, rect.center().y - galley.size().y * 0.5);
        ui.painter()
            .with_clip_rect(clip)
            .galley(text_pos, galley, fg);
    }

    response.on_hover_text(if listening {
        "Press any key or Esc to cancel"
    } else {
        "Click to record hotkey"
    })
}

pub fn draw_dashed_rounded_rect(
    painter: &egui::Painter,
    rect: egui::Rect,
    corner_radius: f32,
    stroke: egui::Stroke,
    dash_len: f32,
    gap_len: f32,
) {
    let r = corner_radius
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);
    let mut points = Vec::new();
    let corner_steps = 4usize;

    let add_arc = |pts: &mut Vec<egui::Pos2>, center: egui::Pos2, start_deg: f32, end_deg: f32| {
        for i in 0..=corner_steps {
            let t = i as f32 / corner_steps as f32;
            let rad = (start_deg + (end_deg - start_deg) * t).to_radians();
            pts.push(egui::pos2(
                center.x + r * rad.cos(),
                center.y + r * rad.sin(),
            ));
        }
    };

    add_arc(
        &mut points,
        egui::pos2(rect.left() + r, rect.top() + r),
        180.0,
        270.0,
    );
    add_arc(
        &mut points,
        egui::pos2(rect.right() - r, rect.top() + r),
        270.0,
        360.0,
    );
    add_arc(
        &mut points,
        egui::pos2(rect.right() - r, rect.bottom() - r),
        0.0,
        90.0,
    );
    add_arc(
        &mut points,
        egui::pos2(rect.left() + r, rect.bottom() - r),
        90.0,
        180.0,
    );
    if let Some(&first) = points.first() {
        points.push(first);
    }

    let step = (dash_len + gap_len).max(1.0);
    let mut dist = 0.0_f32;
    for seg in points.windows(2) {
        let a = seg[0];
        let b = seg[1];
        let len = a.distance(b);
        if len <= f32::EPSILON {
            continue;
        }
        let dir = (b - a) / len;
        let mut cur = 0.0_f32;
        while cur < len {
            let phase = (dist + cur) % step;
            if phase < dash_len {
                let draw_end = (cur + (dash_len - phase)).min(len);
                painter.line_segment([a + dir * cur, a + dir * draw_end], stroke);
                cur = draw_end;
            } else {
                cur = (cur + (step - phase)).min(len);
            }
        }
        dist += len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast_ratio(a: egui::Color32, b: egui::Color32) -> f32 {
        let la = relative_luminance(a);
        let lb = relative_luminance(b);
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn palettes_meet_wcag_aa_text_contrast() {
        for palette in [DARK_PALETTE, LIGHT_PALETTE] {
            assert!(contrast_ratio(palette.primary, palette.on_primary) >= 4.5);
            assert!(contrast_ratio(palette.primary_container, palette.on_primary_container) >= 4.5);
            assert!(
                contrast_ratio(palette.secondary_container, palette.on_secondary_container) >= 4.5
            );
            assert!(
                contrast_ratio(palette.tertiary_container, palette.on_tertiary_container) >= 4.5
            );
            assert!(
                contrast_ratio(palette.positive_container, palette.on_positive_container) >= 4.5
            );
            assert!(contrast_ratio(palette.error_container, palette.on_error_container) >= 4.5);
            assert!(contrast_ratio(palette.warning_container, palette.on_warning_container) >= 4.5);
            assert!(contrast_ratio(palette.surface, palette.on_surface) >= 4.5);
            assert!(contrast_ratio(palette.surface_container, palette.on_surface_variant) >= 4.5);
        }
    }

    #[test]
    fn auto_contrast_chooses_accessible_ink_for_custom_colors() {
        let white = egui::Color32::WHITE;
        let black = egui::Color32::BLACK;
        let bright_yellow = egui::Color32::from_rgb(250, 220, 40);
        let deep_teal = egui::Color32::from_rgb(0, 72, 66);

        assert!(contrast_ratio(white, auto_contrast_on_color(white)) >= 4.5);
        assert!(contrast_ratio(black, auto_contrast_on_color(black)) >= 4.5);
        assert!(contrast_ratio(bright_yellow, auto_contrast_on_color(bright_yellow)) >= 4.5);
        assert!(contrast_ratio(deep_teal, auto_contrast_on_color(deep_teal)) >= 4.5);
    }
}
