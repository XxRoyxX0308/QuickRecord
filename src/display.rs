//! The black display on the left: the screens, the apps, or the camera.

use crate::layout::{Corner, Size, bounds, camera_place, camera_rounding, fit, pack};
use crate::previews::{Previews, Subject};
use crate::sources::{Screen, Target, Window};
use crate::theme::{self, bold, one_line, regular};
use eframe::egui::{
    self, Align2, Color32, Pos2, Rect, Role, Sense, Stroke, StrokeKind, TextureHandle, Vec2,
    WidgetInfo, pos2, vec2,
};
use eframe::epaint::RectShape;
use egui_phosphor::fill as icon;

/// The camera on top of what is recorded.
#[derive(Clone, Copy)]
pub struct Overlay {
    pub corner: Corner,
    pub size: Size,
}

const WHOLE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

/// All screens as they stand on the desk. Returns the one that was clicked.
pub fn screens<'a>(
    ui: &mut egui::Ui,
    screens: &'a [Screen],
    chosen: impl Fn(&Screen) -> bool,
    overlay: Option<Overlay>,
    previews: &Previews,
) -> Option<&'a Screen> {
    let title = match screens.len() {
        0 => "Looking for screens…",
        1 => "This screen gets recorded.",
        _ => "Click every screen that should be in the movie.",
    };
    let area = heading(ui, title);
    let desk = screens.iter().map(|s| s.place);
    let desk = desk.reduce(|all, place| all.union(place))?;
    let shown = fit(desk.size(), area);
    let scale = shown.width() / desk.width();
    let on_desk = |place: Rect| {
        let corner = shown.min + (place.min - desk.min) * scale;
        Rect::from_min_size(corner, place.size() * scale)
    };

    let mut clicked = None;
    for screen in screens {
        let rect = on_desk(screen.place).shrink(4.0);
        let response = ui.interact(rect, ui.scope_id().with(&screen.id), Sense::click());
        let (enabled, on) = (ui.is_enabled(), chosen(screen));
        response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, on, &screen.name));
        let subject = Subject::Target(Target::Screen(screen.handle));
        picture(ui, rect, previews.get(subject), icon::MONITOR);
        if !on {
            let shade = if response.hovered() { 90 } else { 150 };
            ui.painter()
                .rect_filled(rect, 4, Color32::from_black_alpha(shade));
        }
        outline(ui, rect, on, &response);
        name_tag(ui, rect, &screen.name, screen.place.size());
        if response.clicked() {
            clicked = Some(screen);
        }
    }

    // Shows the camera exactly where it will be in the movie. Screens that are left out leave no
    // hole there, so it can be a different place on the desk.
    if let Some(overlay) = overlay {
        let chosen: Vec<Rect> = screens
            .iter()
            .filter(|s| chosen(s))
            .map(|s| s.place)
            .collect();
        let packed = pack(&chosen);
        for (screen, place) in chosen.iter().zip(&packed) {
            let to_window = |movie: Rect| on_desk(movie.translate(screen.min - place.min));
            let clip = on_desk(*screen).shrink(4.0);
            camera(ui, bounds(&packed), overlay, previews, clip, to_window);
        }
    }
    clicked
}

/// Cards with the windows of all apps. Returns the one that was clicked.
pub fn windows<'a>(
    ui: &mut egui::Ui,
    windows: &'a [Window],
    chosen: Option<isize>,
    overlay: Option<Overlay>,
    previews: &Previews,
) -> Option<&'a Window> {
    let title = if windows.is_empty() {
        "Open the app that you want to record, and it shows up here."
    } else {
        "Click the app that you want to record. Nothing else will be in the movie."
    };
    let area = heading(ui, title);
    const GAP: f32 = 14.0;
    let columns = ((area.width() + GAP) / 230.0).floor().max(1.0);
    let width = (area.width() - 12.0 + GAP) / columns - GAP;
    let picture_height = (width * 0.6).round();
    let card = vec2(width, picture_height + 48.0);

    let mut clicked = None;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(&mut child, |ui| {
            let rows = (windows.len() as f32 / columns).ceil();
            let space = vec2(area.width() - 12.0, rows * (card.y + GAP) + 4.0);
            let (all, _) = ui.allocate_exact_size(space, Sense::hover());
            for (i, window) in windows.iter().enumerate() {
                let (column, row) = (i as f32 % columns, (i as f32 / columns).floor());
                let corner =
                    all.min + vec2(column, row) * (card + Vec2::splat(GAP)) + Vec2::splat(3.0);
                let rect = Rect::from_min_size(corner, card - vec2(3.0, 0.0));
                let response = ui.interact(rect, ui.scope_id().with(window.handle), Sense::click());
                let (enabled, on) = (ui.is_enabled(), chosen == Some(window.handle));
                let name = format!("{}, {}", window.app, window.title);
                response
                    .widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, on, &name));
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                draw_card(
                    ui,
                    rect,
                    picture_height,
                    window,
                    on,
                    &response,
                    overlay,
                    previews,
                );
                if response.on_hover_text(&window.title).clicked() {
                    clicked = Some(window);
                }
            }
        });
    clicked
}

#[allow(clippy::too_many_arguments)]
fn draw_card(
    ui: &egui::Ui,
    rect: Rect,
    picture_height: f32,
    window: &Window,
    on: bool,
    response: &egui::Response,
    overlay: Option<Overlay>,
    previews: &Previews,
) {
    let painter = ui.painter();
    let fill = if response.hovered() {
        theme::GLASS_LINE
    } else {
        theme::GLASS_RAISED
    };
    painter.rect_filled(rect, 6, fill);
    let top = Rect::from_min_size(rect.min, vec2(rect.width(), picture_height)).shrink(6.0);
    let texture = previews.get(Subject::Target(Target::Window(window.handle)));
    let place = texture.map_or(top, |texture| fit(texture.resolution_vec2(), top));
    picture(
        ui,
        place,
        texture.filter(|_| !window.minimized),
        icon::APP_WINDOW,
    );
    if window.minimized {
        let below = top.center() + vec2(0.0, 32.0);
        let color = theme::GLASS_SOFT;
        painter.text(
            below,
            Align2::CENTER_CENTER,
            "Minimized",
            regular(13.0),
            color,
        );
    }
    if let Some(overlay) = overlay.filter(|_| on && texture.is_some()) {
        // The size does not matter here, only the shape.
        let movie = place.size() * 4.0;
        let to_window = |rect: Rect| (rect * 0.25).translate(place.min.to_vec2());
        camera(ui, movie, overlay, previews, place, to_window);
    }
    outline(ui, rect, on, response);

    let text = pos2(rect.left() + 9.0, rect.top() + picture_height + 1.0);
    let width = rect.width() - 18.0;
    let app = one_line(painter, &window.app, bold(14.5), theme::GLASS_INK, width);
    let title = one_line(
        painter,
        &window.title,
        regular(12.5),
        theme::GLASS_SOFT,
        width,
    );
    painter.galley(text, app, theme::GLASS_INK);
    painter.galley(text + vec2(0.0, 20.0), title, theme::GLASS_SOFT);
}

/// Nothing but the camera, or a sentence about why there is none.
pub fn only_camera(ui: &mut egui::Ui, waiting: &str, previews: &Previews) {
    let area = heading(ui, "The camera fills the whole movie.");
    match previews.get(Subject::Camera) {
        Some(texture) => {
            let place = fit(texture.resolution_vec2(), area).shrink(2.0);
            picture(ui, place, Some(texture), icon::WEBCAM);
            let stroke = Stroke::new(3.0, theme::RED_LIGHT);
            ui.painter()
                .rect_stroke(place, 4, stroke, StrokeKind::Outside);
        }
        None => {
            let center = area.center();
            let painter = ui.painter();
            let color = theme::GLASS_LINE;
            let above = center - vec2(0.0, 34.0);
            painter.text(
                above,
                Align2::CENTER_CENTER,
                icon::WEBCAM,
                regular(56.0),
                color,
            );
            let width = area.width().min(460.0);
            let color = theme::GLASS_INK;
            let text = painter.layout(waiting.to_owned(), regular(16.0), color, width);
            painter.galley(center + vec2(-text.size().x / 2.0, 12.0), text, color);
        }
    }
}

/// A line of text at the top. Returns the space that is left below.
fn heading(ui: &egui::Ui, text: &str) -> Rect {
    let area = ui.max_rect();
    let place = area.left_top() + vec2(2.0, 0.0);
    let line = one_line(
        ui.painter(),
        text,
        regular(15.0),
        theme::GLASS_INK,
        area.width(),
    );
    ui.painter().galley(place, line, theme::GLASS_INK);
    area.with_min_y(area.top() + 34.0)
}

fn picture(ui: &egui::Ui, rect: Rect, texture: Option<&TextureHandle>, instead: &str) {
    let painter = ui.painter();
    match texture {
        Some(texture) => {
            painter.image(texture.id(), rect, WHOLE, Color32::WHITE);
        }
        None => {
            painter.rect_filled(rect, 4, theme::GLASS_RAISED);
            let color = theme::GLASS_LINE;
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                instead,
                regular(36.0),
                color,
            );
        }
    }
}

fn outline(ui: &egui::Ui, rect: Rect, on: bool, response: &egui::Response) {
    let (width, color) = match (on, response.hovered()) {
        (true, _) => (3.0, theme::RED_LIGHT),
        (false, true) => (2.0, theme::GLASS_SOFT),
        (false, false) => (1.0, theme::GLASS_LINE),
    };
    let stroke = Stroke::new(width, color);
    ui.painter()
        .rect_stroke(rect, 5, stroke, StrokeKind::Middle);
    if on {
        theme::check(ui.painter(), rect.right_top() + vec2(-21.0, 21.0));
    }
    theme::focus_ring(ui, response, theme::GLASS_INK);
}

fn name_tag(ui: &egui::Ui, rect: Rect, name: &str, size: Vec2) {
    let painter = ui.painter();
    let name = painter.layout_no_wrap(name.to_owned(), bold(14.0), theme::GLASS_INK);
    let size = format!("{} × {}", size.x, size.y);
    let size = painter.layout_no_wrap(size, regular(12.5), theme::GLASS_SOFT);
    let width = name.size().x + size.size().x + 26.0;
    let corner = rect.left_bottom() + vec2(8.0, -34.0);
    let tag = Rect::from_min_size(corner, vec2(width, 26.0));
    painter.rect_filled(tag, 4, theme::GLASS.gamma_multiply(0.92));
    let middle = |height: f32| tag.center().y - height / 2.0;
    let place = pos2(tag.left() + 9.0, middle(name.size().y));
    let next = pos2(place.x + name.size().x + 8.0, middle(size.size().y));
    painter.galley(place, name, theme::GLASS_INK);
    painter.galley(next, size, theme::GLASS_SOFT);
}

/// Draws the camera into a movie of this size. `to_window` tells where that is on the display.
fn camera(
    ui: &egui::Ui,
    movie: Vec2,
    overlay: Overlay,
    previews: &Previews,
    clip: Rect,
    to_window: impl Fn(Rect) -> Rect,
) {
    let texture = previews.get(Subject::Camera);
    let shape = texture.map_or(vec2(16.0, 9.0), |texture| texture.resolution_vec2());
    let place = camera_place(movie, shape, overlay.corner, overlay.size);
    let shown = to_window(place);
    let rounding = camera_rounding(shown);
    let painter = ui.painter().with_clip_rect(clip.intersect(ui.clip_rect()));
    match texture {
        Some(texture) => {
            let shape = RectShape::filled(shown, rounding, Color32::WHITE);
            painter.add(shape.with_texture(texture.id(), WHOLE));
        }
        None => {
            painter.rect_filled(shown, rounding, theme::GLASS_LINE);
            let center: Pos2 = shown.center();
            let font = regular(shown.height() * 0.5);
            let color = theme::GLASS_INK;
            painter.text(center, Align2::CENTER_CENTER, icon::WEBCAM, font, color);
        }
    }
}
