//! Colors, fonts and small building blocks of the window.
//! The look comes from a silver tape deck: a metal front with keys, a black glass display, amber
//! lamps for the sound, and one red key. Red always means that something gets recorded.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Galley, Margin, Painter, Pos2, Rect,
    Response, Role, Sense, Stroke, StrokeKind, TextStyle, Vec2, WidgetInfo, pos2, vec2,
};
use std::path::Path;
use std::sync::Arc;

pub const METAL: Color32 = Color32::from_rgb(0xD5, 0xD8, 0xDB);
pub const KEY: Color32 = Color32::from_rgb(0xEC, 0xEE, 0xEF);
pub const KEY_HOVER: Color32 = Color32::from_rgb(0xFA, 0xFB, 0xFB);
pub const KEY_DOWN: Color32 = Color32::from_rgb(0xC0, 0xC5, 0xC9);
pub const LINE: Color32 = Color32::from_rgb(0xA9, 0xAF, 0xB5);
pub const INK: Color32 = Color32::from_rgb(0x1A, 0x1D, 0x20);
pub const INK_SOFT: Color32 = Color32::from_rgb(0x4C, 0x53, 0x5A);

pub const GLASS: Color32 = Color32::from_rgb(0x12, 0x15, 0x17);
pub const GLASS_RAISED: Color32 = Color32::from_rgb(0x26, 0x2B, 0x2F);
pub const GLASS_LINE: Color32 = Color32::from_rgb(0x4A, 0x52, 0x58);
pub const GLASS_INK: Color32 = Color32::from_rgb(0xEE, 0xF1, 0xF2);
pub const GLASS_SOFT: Color32 = Color32::from_rgb(0xA6, 0xAF, 0xB5);

pub const RED: Color32 = Color32::from_rgb(0xCB, 0x25, 0x1C);
pub const RED_HOVER: Color32 = Color32::from_rgb(0xDD, 0x35, 0x2B);
/// Red that stands out on the glass.
pub const RED_LIGHT: Color32 = Color32::from_rgb(0xFF, 0x4B, 0x3E);
pub const LAMP: Color32 = Color32::from_rgb(0xFF, 0xB2, 0x3D);
pub const ALERT: Color32 = Color32::from_rgb(0x9C, 0x1B, 0x13);

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Light);
    // Also makes the title bar of the window light.
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Light));
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, regular(13.0)),
            (TextStyle::Body, regular(15.0)),
            (TextStyle::Button, regular(15.0)),
            (TextStyle::Heading, bold(17.0)),
            (TextStyle::Monospace, FontId::monospace(14.0)),
        ]
        .into();
        style.interaction.selectable_labels = false;
        style.interaction.tooltip_delay = 0.35;
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(12.0, 6.0);
        style.spacing.interact_size.y = 32.0;

        let v = &mut style.visuals;
        v.panel_fill = METAL;
        v.window_fill = KEY;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.extreme_bg_color = KEY;
        v.override_text_color = None;
        v.selection.bg_fill = KEY_DOWN;
        v.selection.stroke = Stroke::new(1.5, INK);
        v.disabled_alpha = 0.45;

        let set = |w: &mut egui::style::WidgetVisuals, fill: Color32, edge: Color32| {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, edge);
            w.fg_stroke = Stroke::new(1.5, INK);
            w.corner_radius = CornerRadius::same(5);
            w.expansion = 0.0;
        };
        set(&mut v.widgets.noninteractive, METAL, LINE);
        set(&mut v.widgets.inactive, KEY, LINE);
        set(&mut v.widgets.hovered, KEY_HOVER, INK_SOFT);
        set(&mut v.widgets.active, KEY_DOWN, INK);
        set(&mut v.widgets.open, KEY, INK);
    });
}

/// Windows fonts: Segoe UI for Latin letters, and one each for Chinese, Japanese and Korean,
/// since the titles of windows can contain them.
fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let windows = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    let folder = Path::new(&windows).join("Fonts");
    let mut load = |files: &[&str]| -> Vec<String> {
        let mut names = Vec::new();
        for file in files {
            if let Ok(bytes) = std::fs::read(folder.join(file)) {
                let data = egui::FontData::from_owned(bytes);
                fonts.font_data.insert((*file).to_owned(), Arc::new(data));
                names.push((*file).to_owned());
            }
        }
        names
    };
    let regular = load(&["segoeui.ttf", "msjh.ttc", "YuGothR.ttc", "malgun.ttf"]);
    let mut bold = load(&["seguisb.ttf", "msjhbd.ttc"]);
    bold.extend(regular.iter().skip(2).cloned());
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Fill);
    let icons = "phosphor".to_owned();
    for (family, names) in [
        (FontFamily::Proportional, regular),
        (FontFamily::Name("bold".into()), bold),
    ] {
        let icons = [icons.clone()];
        let list = names.into_iter().chain(icons).chain(fallback.clone());
        fonts.families.insert(family, list.collect());
    }
    fonts
}

/// Shows people who use the keyboard where they are.
pub fn focus_ring(ui: &egui::Ui, response: &Response, color: Color32) {
    if response.has_focus() {
        let stroke = Stroke::new(2.0, color);
        let rect = response.rect.expand(3.0);
        ui.painter()
            .rect_stroke(rect, 8, stroke, StrokeKind::Outside);
    }
}

pub fn button(ui: &mut egui::Ui, text: &str) -> Response {
    let response = ui.add(egui::Button::new(text).min_size(vec2(0.0, 32.0)));
    focus_ring(ui, &response, INK);
    response
}

/// The one key that matters most.
pub fn red_button(ui: &mut egui::Ui, text: &str, size: Vec2) -> Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for (w, fill) in [
            (&mut widgets.inactive, RED),
            (&mut widgets.hovered, RED_HOVER),
            (&mut widgets.active, ALERT),
        ] {
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, fill);
            w.fg_stroke = Stroke::new(1.5, Color32::WHITE);
        }
        let text = egui::RichText::new(text).font(bold(17.0));
        let response = ui.add_sized(size, egui::Button::new(text));
        focus_ring(ui, &response, INK);
        response
    })
    .inner
}

/// Keys next to each other, of which one is always down. Returns the one that was clicked.
pub fn keys<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    group: &str,
    options: &[(T, &str)],
    current: T,
    height: f32,
) -> Option<T> {
    let mut clicked = None;
    let space = vec2(ui.available_width(), height);
    let (area, _) = ui.allocate_exact_size(space, Sense::hover());
    let width = area.width() / options.len() as f32;
    for (i, (value, name)) in options.iter().enumerate() {
        let left = area.left() + width * i as f32;
        let rect = Rect::from_min_size(pos2(left, area.top()), vec2(width - 2.0, height));
        let response = ui.interact(rect, ui.scope_id().with((group, i)), Sense::click());
        let (down, enabled) = (*value == current, ui.is_enabled());
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, down, *name));
        let (fill, ink) = match (down, response.hovered()) {
            (true, _) => (INK, GLASS_INK),
            (false, true) => (KEY_HOVER, INK),
            (false, false) => (KEY, INK),
        };
        let stroke = Stroke::new(1.0, if down { INK } else { LINE });
        let painter = ui.painter();
        painter.rect(rect, 5, fill, stroke, StrokeKind::Inside);
        let font = if height > 34.0 {
            bold(15.0)
        } else {
            regular(14.0)
        };
        painter.text(rect.center(), Align2::CENTER_CENTER, name, font, ink);
        focus_ring(ui, &response, INK);
        if response.clicked() {
            clicked = Some(*value);
        }
    }
    clicked
}

/// A name with a switch at the right end. The switch is red while it is on.
pub fn switch(ui: &mut egui::Ui, on: &mut bool, icon: &str, name: &str) -> Response {
    let size = vec2(ui.available_width(), 32.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let (enabled, now) = (ui.is_enabled(), *on);
    response.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, now, name));
    let painter = ui.painter();
    let left = rect.left_center();
    painter.text(left, Align2::LEFT_CENTER, icon, regular(19.0), INK);
    let place = left + vec2(29.0, 0.0);
    painter.text(place, Align2::LEFT_CENTER, name, bold(16.0), INK);

    let slot = Rect::from_center_size(rect.right_center() - vec2(23.0, 0.0), vec2(44.0, 24.0));
    let shift = ui.ctx().animate_bool_responsive(response.id, *on);
    let fill = KEY_DOWN.lerp_to_gamma(RED, shift);
    let edge = if response.hovered() { INK } else { INK_SOFT };
    let painter = ui.painter();
    painter.rect(slot, 12, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    let x = egui::lerp(slot.left() + 12.0..=slot.right() - 12.0, shift);
    let edge = Stroke::new(1.0, INK_SOFT);
    painter.circle(pos2(x, slot.center().y), 8.5, KEY_HOVER, edge);
    focus_ring(ui, &response, INK);
    response
}

/// A row of lamps that shows how loud something is, from 0 to 1.
pub fn lamps(painter: &Painter, rect: Rect, loudness: f32) {
    const COUNT: usize = 24;
    painter.rect_filled(rect, 4, GLASS);
    let area = rect.shrink2(vec2(5.0, 4.0));
    let step = area.width() / COUNT as f32;
    // Ears do not hear steps of loudness evenly. The first lamp is at -48 dB.
    let decibels = 20.0 * loudness.max(1e-6).log10();
    let lit = ((decibels + 48.0) / 48.0 * COUNT as f32).ceil() as i32;
    for i in 0..COUNT {
        let on = (i as i32) < lit;
        let color = match i {
            22.. if on => RED_LIGHT,
            _ if on => LAMP,
            _ => GLASS_RAISED,
        };
        let left = area.left() + step * i as f32;
        let lamp = Rect::from_min_size(pos2(left, area.top()), vec2(step - 2.0, area.height()));
        painter.rect_filled(lamp, 1, color);
    }
}

/// Text in a single line, which ends with "..." if there is not enough space.
pub fn one_line(
    painter: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    painter.layout_job(job)
}

/// A round check mark.
pub fn check(painter: &Painter, center: Pos2) {
    painter.circle(center, 13.0, RED, Stroke::new(2.0, GLASS_INK));
    let icon = egui_phosphor::fill::CHECK_FAT;
    let color = Color32::WHITE;
    painter.text(center, Align2::CENTER_CENTER, icon, regular(14.0), color);
}

pub fn alert(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(egui::RichText::new(text).size(14.0).color(ALERT)).wrap());
}

pub fn soft(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).size(14.0).color(INK_SOFT)
}

/// The black display, with room for something in it.
pub fn glass() -> egui::Frame {
    egui::Frame::new()
        .fill(GLASS)
        .corner_radius(10)
        .stroke(Stroke::new(1.0, INK_SOFT))
        .inner_margin(Margin::same(16))
}

/// 3661.5 -> "1:01:01"
pub fn time_label(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    let (hours, minutes, rest) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{rest:02}")
    } else {
        format!("{minutes}:{rest:02}")
    }
}

/// The icon: a red key on black glass, in a silver front.
pub fn icon(size: u32) -> egui::IconData {
    let pixel = 1.0 / size as f32;
    let cover = |inside: f32| (inside / pixel + 0.5).clamp(0.0, 1.0);
    // Distance to the edge of a square with round corners, positive inside.
    let square = |p: Vec2, half: f32, corner: f32| {
        let q = p.abs() - Vec2::splat(half - corner);
        corner - q.max(Vec2::ZERO).length() - q.x.max(q.y).min(0.0)
    };
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            // Position in units of the icon, with its center at zero.
            let p = (vec2(x as f32, y as f32) + Vec2::splat(0.5)) * pixel - Vec2::splat(0.5);
            let mut color = KEY.lerp_to_gamma(LINE, p.y + 0.5);
            color = color.lerp_to_gamma(GLASS, cover(square(p, 0.4, 0.12)));
            color = color.lerp_to_gamma(RED_LIGHT, cover(0.23 - p.length()));
            let alpha = cover(square(p, 0.5, 0.2));
            rgba.extend([
                color.r(),
                color.g(),
                color.b(),
                (alpha * 255.0).round() as u8,
            ]);
        }
    }
    egui::IconData {
        rgba,
        width: size,
        height: size,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn time_labels() {
        assert_eq!(super::time_label(0.0), "0:00");
        assert_eq!(super::time_label(75.9), "1:15");
        assert_eq!(super::time_label(3661.5), "1:01:01");
    }
}
