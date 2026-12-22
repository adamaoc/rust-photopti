//! The full-window cover crop. Mouse and keyboard can both do everything.

use eframe::egui::{
    self, Color32, CursorIcon, Event, EventFilter, Id, Key, Modifiers, Rect, Role, Sense, Stroke,
    StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use eframe::epaint::RectShape;

use super::WINDOW_BUTTONS;
use super::theme::{self, ACCENT, FIELD};
use crate::app::{EditState, Pictures, Session, Workers};
use crate::crop::CropBox;
use crate::ui::gallery::file_name;

const STEP: f64 = 1.0;
const BIG_STEP: f64 = 5.0;
const RESIZE_STEP: f64 = 2.0;
const HANDLE: f32 = 18.0;
const SHADE: Color32 = Color32::from_black_alpha(165);

/// The box when a corner drag began, and the pointer's position then.
type CornerDrag = (CropBox, egui::Pos2);

/// Returns true once the photo's shape is known and the crop can be edited.
pub fn show(ui: &mut Ui, session: &mut Session, pictures: &mut Pictures, workers: &Workers) {
    let Some(photo) = session.cover().map(|cover| cover.image.clone()) else { return };
    let texture = pictures.preview(&photo, workers);
    let aspect = pictures
        .aspect(&photo)
        .or_else(|| texture.as_ref().map(|texture| f64::from(texture.aspect_ratio())));

    let space = ui.available_rect_before_wrap();
    // The title bar strip is free while cropping, so the heading goes there.
    let top = ui.max_rect().min;
    let bar = Rect::from_min_max(top, pos2(space.right(), top.y + theme::TITLE_BAR));
    show_header(ui, bar.with_min_x(bar.left() + WINDOW_BUTTONS), session, &file_name(&photo));
    let stage = Rect::from_min_max(
        pos2(space.left() + 28.0, space.top() + 12.0),
        space.max - vec2(28.0, 58.0),
    );
    let help = "Drag to move. Drag the corner to resize. Arrow keys and + − also work.";
    ui.painter().text(
        pos2(space.center().x, space.bottom() - 30.0),
        egui::Align2::CENTER_CENTER,
        help,
        egui::FontId::proportional(13.0),
        theme::MUTED,
    );

    let Some(aspect) = aspect else {
        let text = if pictures.info(&photo) == Some(None) {
            "This photo cannot be shown, so it cannot be cropped."
        } else {
            "Loading…"
        };
        ui.put(stage, egui::Label::new(theme::muted(text)));
        return;
    };

    let frame = fit(aspect as f32, stage);
    match texture {
        Some(texture) => {
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let shape =
                RectShape::filled(frame, 4.0, Color32::WHITE).with_texture(texture.id(), whole);
            ui.painter().add(shape);
        }
        None => {
            ui.painter().rect_filled(frame, 4.0, FIELD);
        }
    }
    edit_box(ui, session, frame, aspect);
}

fn show_header(ui: &mut Ui, rect: Rect, session: &Session, name: &str) {
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    ui.horizontal_centered(|ui| {
        ui.label(theme::heading("Crop the cover"));
        ui.label(theme::muted(name));
        let state = match session.edit_state() {
            EditState::Unchanged => "",
            EditState::NewCover => "Not saved yet",
            EditState::Changed => "Unsaved changes",
            EditState::ConfirmDiscard => "Press Esc again to discard your changes",
        };
        if !state.is_empty() {
            ui.label(egui::RichText::new(state).font(theme::medium(13.0)).color(theme::WARNING));
        }
    });
}

fn fit(aspect: f32, space: Rect) -> Rect {
    let width = space.width().min(space.height() * aspect);
    Rect::from_center_size(space.center(), vec2(width, width / aspect))
}

fn edit_box(ui: &mut Ui, session: &mut Session, frame: Rect, aspect: f64) {
    let Some(crop) = session.crop_mut() else { return };
    let on_screen = |area: CropBox| {
        let at = |x: f64, y: f64| frame.lerp_inside(vec2(x as f32 / 100.0, y as f32 / 100.0));
        Rect::from_min_max(at(area.x, area.y), at(area.x + area.width, area.y + area.height))
    };
    let percent = |delta: egui::Vec2| {
        (f64::from(delta.x / frame.width()) * 100.0, f64::from(delta.y / frame.height()) * 100.0)
    };

    let area = on_screen(crop.area());
    let id = Id::unique("crop box");
    let body = ui.interact(area, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::Grab);
    let corner_rect = Rect::from_center_size(area.max, egui::Vec2::splat(HANDLE * 1.8));
    let corner_id = id.with("corner");
    let corner =
        ui.interact(corner_rect, corner_id, Sense::drag()).on_hover_cursor(CursorIcon::ResizeNwSe);
    let position = crop.area();
    body.widget_info(|| {
        let text = format!(
            "Cover crop area, {:.0}% from left, {:.0}% from top, {:.0}% wide",
            position.x, position.y, position.width
        );
        WidgetInfo::labeled(Role::Group, true, text)
    });

    if body.dragged() && body.drag_delta() != egui::Vec2::ZERO {
        let (dx, dy) = percent(body.drag_delta());
        session.change_crop(|crop| crop.move_by(dx, dy));
    }
    if corner.drag_started()
        && let Some(pointer) = ui.input(|input| input.pointer.press_origin())
    {
        ui.data_mut(|data| data.insert_temp::<CornerDrag>(corner_id, (position, pointer)));
    }
    if corner.dragged()
        && let (Some((start, origin)), Some(pointer)) =
            (ui.data(|data| data.get_temp::<CornerDrag>(corner_id)), corner.interact_pointer_pos())
        && pointer != origin
    {
        let (dx, dy) = percent(pointer - origin);
        session.change_crop(|crop| crop.drag_corner(start, dx, dy, aspect));
    }
    if body.clicked() || body.drag_started() || corner.drag_started() {
        body.request_focus();
    }
    // Take the keyboard when the editor opens and whenever nothing else has it.
    if ui.memory(|memory| memory.focused().is_none()) {
        body.request_focus();
    }
    if body.has_focus() {
        let keys =
            EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(id, keys));
        // egui only honours that from the second frame with focus. Without that
        // frame, the first arrow key would jump to another control.
        if !ui.memory(|memory| memory.had_focus_last_frame(id)) {
            ui.ctx().request_repaint();
        }
        read_keys(ui, session, aspect);
    }
    if let Some(crop) = session.crop_mut() {
        draw_box(ui, frame, on_screen(crop.area()), body.has_focus());
    }
}

fn read_keys(ui: &Ui, session: &mut Session, aspect: f64) {
    let events = ui.input(|input| input.events.clone());
    for event in events {
        let Event::Key { key, pressed: true, modifiers, .. } = event else { continue };
        if modifiers.command {
            continue;
        }
        let step = if modifiers.contains(Modifiers::SHIFT) { BIG_STEP } else { STEP };
        match key {
            Key::ArrowLeft => session.change_crop(|crop| crop.move_by(-step, 0.0)),
            Key::ArrowRight => session.change_crop(|crop| crop.move_by(step, 0.0)),
            Key::ArrowUp => session.change_crop(|crop| crop.move_by(0.0, -step)),
            Key::ArrowDown => session.change_crop(|crop| crop.move_by(0.0, step)),
            Key::Plus | Key::Equals => {
                session.change_crop(|crop| crop.grow_by(RESIZE_STEP, aspect))
            }
            Key::Minus => session.change_crop(|crop| crop.grow_by(-RESIZE_STEP, aspect)),
            Key::Enter => {
                session.save_cover();
                return;
            }
            _ => {}
        }
    }
}

fn draw_box(ui: &Ui, frame: Rect, area: Rect, focused: bool) {
    let painter = ui.painter();
    for shade in [
        Rect::from_min_max(frame.min, pos2(frame.right(), area.top())),
        Rect::from_min_max(pos2(frame.left(), area.bottom()), frame.max),
        Rect::from_min_max(pos2(frame.left(), area.top()), area.left_bottom()),
        Rect::from_min_max(area.right_top(), pos2(frame.right(), area.bottom())),
    ] {
        painter.rect_filled(shade, 0.0, SHADE);
    }
    let thirds = Stroke::new(1.0, Color32::from_white_alpha(90));
    for part in [1.0 / 3.0, 2.0 / 3.0] {
        let (x, y) = (area.lerp_inside(vec2(part, 0.0)).x, area.lerp_inside(vec2(0.0, part)).y);
        painter.line_segment([pos2(x, area.top()), pos2(x, area.bottom())], thirds);
        painter.line_segment([pos2(area.left(), y), pos2(area.right(), y)], thirds);
    }
    let edge = Stroke::new(if focused { 2.5 } else { 1.5 }, Color32::WHITE);
    painter.rect_stroke(area, 0.0, edge, StrokeKind::Middle);
    painter.circle(area.max, HANDLE / 2.0, ACCENT, Stroke::new(2.0, Color32::WHITE));
}
