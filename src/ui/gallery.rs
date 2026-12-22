//! The photo wall: rows of equal height, filled edge to edge.

use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align2, Color32, Rect, Response, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    WidgetInfo, pos2, vec2,
};
use eframe::epaint::RectShape;

use super::theme::{self, ACCENT, FIELD, MUTED, TEXT};
use super::widgets::{Icon, icon};
use crate::app::{Action, Pictures, Session};

const ROW_HEIGHT: f32 = 176.0;
const GAP: f32 = 6.0;
const MARGIN: f32 = 16.0;
const RADIUS: f32 = 6.0;
/// Used until a photo's real shape is known.
const USUAL_ASPECT: f32 = 1.5;

#[derive(Clone, Debug, PartialEq)]
struct Row {
    photos: Range<usize>,
    top: f32,
    height: f32,
}

/// Splits photos into rows that each fill `width`. The last row keeps the
/// normal height instead of stretching.
fn lay_out(aspects: &[f32], width: f32) -> Vec<Row> {
    let mut rows = Vec::new();
    let (mut start, mut total, mut top) = (0, 0.0, 0.0);
    for (index, aspect) in aspects.iter().enumerate() {
        total += aspect;
        let gaps = GAP * (index - start) as f32;
        let height = (width - gaps) / total;
        let is_last = index + 1 == aspects.len();
        if height <= ROW_HEIGHT || is_last {
            let height = height.min(ROW_HEIGHT);
            rows.push(Row { photos: start..index + 1, top, height });
            top += height + GAP;
            start = index + 1;
            total = 0.0;
        }
    }
    rows
}

pub fn show(
    ui: &mut Ui,
    session: &mut Session,
    pictures: &mut Pictures,
    workers: &crate::app::Workers,
    finished: &HashSet<PathBuf>,
    locked: bool,
    actions: &mut Vec<Action>,
) {
    let width = ui.available_width() - MARGIN * 2.0;
    // Very wide or tall photos are trimmed here, so one cannot take over a row.
    let aspects: Vec<f32> = session
        .photos()
        .iter()
        .map(|photo| pictures.aspect(photo).map_or(USUAL_ASPECT, |a| (a as f32).clamp(0.6, 2.4)))
        .collect();
    let rows = lay_out(&aspects, width);
    let height = rows.last().map_or(0.0, |row| row.top + row.height) + MARGIN;

    ScrollArea::vertical().auto_shrink(false).show_viewport(ui, |ui, viewport| {
        ui.set_height(height);
        let origin = ui.max_rect().min + vec2(MARGIN, 0.0);
        // One extra row each way, so a photo is ready before it scrolls in.
        let near = (viewport.top() - ROW_HEIGHT)..(viewport.bottom() + ROW_HEIGHT);
        let visible: Vec<&Row> = rows
            .iter()
            .filter(|row| row.top < near.end && row.top + row.height > near.start)
            .collect();
        let wanted = visible.iter().flat_map(|row| row.photos.clone());
        let photos: Vec<PathBuf> = wanted.map(|index| session.photos()[index].clone()).collect();
        pictures.show(photos.iter().map(PathBuf::as_path), workers);

        for row in visible {
            let mut left = origin.x;
            for index in row.photos.clone() {
                let photo = session.photos()[index].clone();
                let size = vec2(aspects[index] * row.height, row.height);
                let rect = Rect::from_min_size(pos2(left, origin.y + row.top), size);
                left += size.x + GAP;
                tile(
                    ui,
                    rect,
                    &photo,
                    session,
                    pictures,
                    finished.contains(&photo),
                    locked,
                    actions,
                );
            }
        }
    });
}

#[expect(clippy::too_many_arguments, reason = "one call site, and each is plain state")]
fn tile(
    ui: &mut Ui,
    rect: Rect,
    photo: &Path,
    session: &mut Session,
    pictures: &mut Pictures,
    done: bool,
    locked: bool,
    actions: &mut Vec<Action>,
) {
    let name = file_name(photo);
    let id = ui.scope_id().with(photo);
    let response = ui.interact(rect, id, Sense::click());
    if response.clicked() {
        session.select(photo);
    }
    let selected = session.selected() == Some(photo);
    let is_cover = session.is_cover(photo);
    let spoken = if is_cover { format!("{name}, cover image") } else { name.clone() };
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &spoken));

    match pictures.thumbnail(photo) {
        Some(texture) => {
            let uv = fill(texture.aspect_ratio(), rect.aspect_ratio());
            let shape =
                RectShape::filled(rect, RADIUS, Color32::WHITE).with_texture(texture.id(), uv);
            ui.painter().add(shape);
        }
        None => {
            ui.painter().rect_filled(rect, RADIUS, FIELD);
            if pictures.has_failed(photo) {
                let font = egui::FontId::proportional(13.0);
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, "No preview", font, MUTED);
            }
        }
    }

    let star = Rect::from_center_size(rect.right_top() + vec2(-54.0, 22.0), vec2(28.0, 28.0));
    let close = Rect::from_center_size(rect.right_top() + vec2(-22.0, 22.0), vec2(28.0, 28.0));
    let label = if is_cover { "Edit cover crop for" } else { "Make cover:" };
    let mut star_button = ui.interact(star, id.with("cover"), Sense::click());
    let mut close_button = ui.interact(close, id.with("remove"), Sense::click());
    star_button
        .widget_info(|| WidgetInfo::labeled(Role::Button, !locked, format!("{label} {name}")));
    close_button
        .widget_info(|| WidgetInfo::labeled(Role::Button, !locked, format!("Remove {name}")));
    let active = [&response, &star_button, &close_button]
        .into_iter()
        .any(|part| part.hovered() || part.has_focus());
    if active && !locked {
        round_button(ui, &star_button, star, Icon::Star { filled: is_cover });
        round_button(ui, &close_button, close, Icon::Close);
        star_button = star_button.on_hover_text(if is_cover {
            "Edit cover crop"
        } else {
            "Make this the cover"
        });
        close_button = close_button.on_hover_text("Remove from this batch");
    }
    // Outside the check above, because VoiceOver presses them without hovering.
    if star_button.clicked() && !locked {
        session.select(photo);
        session.edit_cover(photo);
    }
    if close_button.clicked() && !locked {
        actions.push(Action::Remove(photo.to_path_buf()));
    }

    if is_cover {
        let font = theme::medium(12.0);
        let text = ui.painter().layout_no_wrap("Cover".into(), font, theme::ON_ACCENT);
        let badge = Rect::from_min_size(
            rect.left_bottom() + vec2(8.0, -30.0),
            text.size() + vec2(16.0, 7.0),
        );
        ui.painter().rect_filled(badge, badge.height() / 2.0, ACCENT);
        ui.painter().galley(badge.center() - text.size() / 2.0, text, theme::ON_ACCENT);
    }
    if done {
        let center = rect.left_top() + vec2(20.0, 20.0);
        ui.painter().circle_filled(center, 11.0, theme::GOOD);
        icon(ui.painter(), center, 13.0, Icon::Tick, theme::BACKGROUND);
    }
    if selected || response.has_focus() {
        let stroke = Stroke::new(3.0, if selected { ACCENT } else { TEXT });
        ui.painter().rect_stroke(rect, RADIUS, stroke, StrokeKind::Inside);
    }
}

fn round_button(ui: &Ui, response: &Response, rect: Rect, kind: Icon) {
    let lit = response.hovered() || response.has_focus();
    let fill = Color32::from_black_alpha(if lit { 235 } else { 165 });
    ui.painter().circle_filled(rect.center(), rect.width() / 2.0, fill);
    icon(ui.painter(), rect.center(), 14.0, kind, if lit { ACCENT } else { Color32::WHITE });
    if response.has_focus() {
        ui.painter().circle_stroke(rect.center(), rect.width() / 2.0, Stroke::new(2.0, ACCENT));
    }
}

/// The part of a picture that fills a frame of another shape, centred.
fn fill(picture: f32, frame: f32) -> Rect {
    let shown =
        if picture > frame { vec2(frame / picture, 1.0) } else { vec2(1.0, picture / frame) };
    Rect::from_center_size(pos2(0.5, 0.5), shown)
}

pub fn file_name(photo: &Path) -> String {
    photo.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_fill_the_width_and_hold_every_photo_once() {
        let aspects: Vec<f32> = (0..50).map(|i| 0.6 + (i % 7) as f32 * 0.3).collect();
        let rows = lay_out(&aspects, 900.0);
        let mut next = 0;
        for (index, row) in rows.iter().enumerate() {
            assert_eq!(row.photos.start, next);
            next = row.photos.end;
            let photos: f32 = aspects[row.photos.clone()].iter().sum::<f32>() * row.height;
            let width = photos + GAP * (row.photos.len() - 1) as f32;
            assert!(width <= 900.5 && row.height <= ROW_HEIGHT);
            assert!(index + 1 == rows.len() || width > 899.5);
        }
        assert_eq!(next, 50);
    }

    #[test]
    fn one_photo_is_not_stretched() {
        assert_eq!(lay_out(&[1.5], 900.0), [Row { photos: 0..1, top: 0.0, height: ROW_HEIGHT }]);
        assert!(lay_out(&[], 900.0).is_empty());
    }
}
