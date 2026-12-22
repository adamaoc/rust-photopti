//! The settings panel on the right, and the action area pinned to its foot.

use std::path::Path;

use eframe::egui::{self, Color32, Frame, Margin, Rect, ScrollArea, Sense, Ui, pos2, vec2};
use eframe::epaint::RectShape;

use super::gallery::file_name;
use super::theme::{self, ACCENT, FIELD, FIELD_HOVER, GOOD, LINE, PANEL_PADDING};
use super::widgets::{Kind, button, choice, field, slider, switch};
use crate::app::{Action, Pictures, Run, Session, describe_result};
use crate::batch::{Cover, Summary};
use crate::crop::{Aspect, MAX_DIMENSION, Orientation};
use crate::imaging::Format;
use crate::labels::{file_size, percent_saved, plural};
use crate::settings::{MAX_PERCENT, ResizeMode, Settings};

const SECTION_GAP: f32 = 20.0;

/// What is typed in the number boxes, which may not be a valid number yet.
pub struct NumberBoxes {
    width: String,
    percent: String,
    cover_width: String,
    cover_height: String,
    cover_size: (u32, u32),
    width_ok: bool,
    percent_ok: bool,
    cover_ok: bool,
    uses_percent: bool,
}

impl NumberBoxes {
    pub fn new(settings: &Settings) -> Self {
        NumberBoxes {
            width: settings.width.to_string(),
            percent: settings.percent.to_string(),
            cover_width: String::new(),
            cover_height: String::new(),
            cover_size: (0, 0),
            width_ok: true,
            percent_ok: true,
            cover_ok: true,
            uses_percent: settings.resize_mode == ResizeMode::Percent,
        }
    }

    pub fn problem(&self) -> Option<String> {
        if self.uses_percent {
            (!self.percent_ok).then(|| "Enter a percentage from 1 to 1000.".into())
        } else {
            (!self.width_ok).then(|| "Enter a whole-number width from 1 to 20,000 px.".into())
        }
    }

    pub fn cover_problem(&self) -> Option<String> {
        (!self.cover_ok).then(|| "Enter a cover size from 1 to 20,000 px on each side.".into())
    }

    /// Follows the crop when something other than typing changed its size.
    fn follow_cover(&mut self, size: (u32, u32)) {
        if self.cover_size != size {
            self.cover_size = size;
            self.cover_width = size.0.to_string();
            self.cover_height = size.1.to_string();
            self.cover_ok = true;
        }
    }
}

fn whole_number(text: &str) -> Option<u32> {
    text.trim().parse().ok().filter(|number| (1..=MAX_DIMENSION).contains(number))
}

pub fn show(
    ui: &mut Ui,
    session: &mut Session,
    pictures: &mut Pictures,
    run: &Run,
    boxes: &mut NumberBoxes,
    actions: &mut Vec<Action>,
) {
    let cropping = session.is_editing_cover();
    let foot = Frame::new().inner_margin(Margin {
        left: PANEL_PADDING,
        right: PANEL_PADDING,
        top: 14,
        bottom: 18,
    });
    egui::Panel::bottom("actions").frame(foot).show_separator_line(true).show(ui, |ui| {
        if cropping {
            show_crop_actions(ui, session, pictures, boxes);
        } else {
            show_batch_actions(ui, session, run, actions);
        }
    });
    let body = Margin { left: PANEL_PADDING, right: PANEL_PADDING, top: 20, bottom: 20 };
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        Frame::new().inner_margin(body).show(ui, |ui| {
            if cropping {
                show_crop_controls(ui, session, pictures, boxes);
            } else {
                ui.add_enabled_ui(!run.is_working(), |ui| {
                    show_settings(ui, session, boxes, actions);
                    if let Some(cover) = session.cover().cloned() {
                        divider(ui);
                        show_cover(ui, &cover, session, pictures);
                    }
                    if let Some(photo) = session.selected().map(Path::to_path_buf) {
                        divider(ui);
                        show_photo(ui, &photo, session, pictures);
                    }
                });
            }
        });
    });
}

fn divider(ui: &mut Ui) {
    ui.add_space(SECTION_GAP - 8.0);
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0.0, LINE);
    ui.add_space(SECTION_GAP - 8.0);
}

fn show_settings(
    ui: &mut Ui,
    session: &mut Session,
    boxes: &mut NumberBoxes,
    actions: &mut Vec<Action>,
) {
    let needs_folder = session.needs_output_base();
    let folder = session.output_base().map(|folder| folder.display().to_string());
    let settings = &mut session.settings;

    ui.label(theme::strong("Resize"));
    let modes = [(ResizeMode::Width, "To a width"), (ResizeMode::Percent, "By percent")];
    choice(ui, "Resize", &mut settings.resize_mode, &modes);
    boxes.uses_percent = settings.resize_mode == ResizeMode::Percent;
    let full = ui.available_width();
    if boxes.uses_percent {
        if field(ui, "Percent", &mut boxes.percent, "50", "%", full).changed() {
            let typed = boxes.percent.trim().parse::<f64>().ok();
            let valid = typed.filter(|percent| (1.0..=MAX_PERCENT).contains(percent));
            boxes.percent_ok = valid.is_some();
            settings.percent = valid.unwrap_or(settings.percent);
        }
    } else if field(ui, "Width", &mut boxes.width, "800", "px", full).changed() {
        let valid = whole_number(&boxes.width);
        boxes.width_ok = valid.is_some();
        settings.width = valid.unwrap_or(settings.width);
    }
    ui.add_space(SECTION_GAP - 8.0);

    ui.label(theme::strong("Format"));
    let formats = Format::ALL.map(|format| (format, format.label()));
    choice(ui, "Format", &mut settings.format, &formats);
    ui.add_space(SECTION_GAP - 8.0);

    let mut quality = f64::from(settings.quality);
    if slider(ui, "Quality", &mut quality, 1.0..=100.0, "") {
        settings.quality = quality as u8;
    }
    ui.add_space(SECTION_GAP - 8.0);

    if !boxes.uses_percent {
        switch(
            ui,
            &mut settings.enlarge,
            "Enlarge small photos",
            "Stretch photos narrower than the width",
        );
        ui.add_space(6.0);
    }
    switch(
        ui,
        &mut settings.keep_metadata,
        "Keep photo details",
        "Camera, date, copyright and location",
    );
    if settings.format == Format::Jpeg {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label("Background");
                ui.label(theme::muted("Fills see-through areas").size(12.5));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().interact_size = vec2(38.0, 26.0);
                ui.color_edit_button_srgb(&mut settings.background)
                    .on_hover_text("Background colour for see-through areas");
            });
        });
    }
    divider(ui);

    ui.label(theme::strong("Output folder"));
    field(ui, "Output folder", &mut settings.output_name, "Opti", "", full);
    if needs_folder {
        ui.label(theme::muted(
            "Your photos come from more than one folder. Choose where this folder goes.",
        ));
        if let Some(folder) = &folder {
            ui.label(theme::strong(folder.as_str()));
        }
        let text = if folder.is_some() { "Change place…" } else { "Choose place…" };
        if button(ui, text, Kind::Quiet, Some(full)).clicked() {
            actions.push(Action::PickOutputFolder);
        }
    }
    ui.add_space(SECTION_GAP - 8.0);
    ui.label(theme::strong("Rename"));
    field(ui, "Rename", &mut session.rename, "Keep original names", "", full);
    let base = session.rename.trim();
    if !base.is_empty() {
        let end = session.settings.format.extension();
        ui.label(theme::muted(format!("{base}-001.{end}, {base}-002.{end}, …")));
    }
}

fn show_photo(ui: &mut Ui, photo: &Path, session: &mut Session, pictures: &Pictures) {
    ui.label(theme::strong(file_name(photo)));
    let details = match pictures.info(photo) {
        None => "Loading…".to_string(),
        Some(None) => "This file cannot be read".to_string(),
        Some(Some(info)) => format!(
            "{} × {} · {} · {}",
            info.width,
            info.height,
            file_size(info.bytes),
            info.format
        ),
    };
    ui.label(theme::muted(details));
    if let Some(folder) = photo.parent() {
        ui.label(theme::muted(folder.display().to_string()))
            .on_hover_text(photo.display().to_string());
    }
    let text = if session.is_cover(photo) { "Edit cover crop" } else { "Make this the cover" };
    if button(ui, text, Kind::Quiet, Some(ui.available_width())).clicked() {
        session.edit_cover(photo);
    }
}

fn show_cover(ui: &mut Ui, cover: &Cover, session: &mut Session, pictures: &mut Pictures) {
    ui.label(theme::strong("Cover image"));
    let (width, height) = cover.crop.output_size();
    let space = vec2(ui.available_width(), 160.0);
    let scale = (space.x / width as f32).min(space.y / height as f32);
    let size = vec2(width as f32 * scale, height as f32 * scale);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    match pictures.thumbnail(&cover.image) {
        Some(texture) => {
            let area = cover.crop.area();
            let at = |x: f64, y: f64| pos2(x as f32 / 100.0, y as f32 / 100.0);
            let uv = Rect::from_min_max(
                at(area.x, area.y),
                at(area.x + area.width, area.y + area.height),
            );
            let shape = RectShape::filled(rect, 6.0, Color32::WHITE).with_texture(texture.id(), uv);
            ui.painter().add(shape);
        }
        None => {
            ui.painter().rect_filled(rect, 6.0, FIELD);
        }
    }
    ui.label(theme::muted(format!("{}\n{}", file_name(&cover.image), cover.crop.describe())));
    ui.horizontal(|ui| {
        let half = (ui.available_width() - 8.0) / 2.0;
        if button(ui, "Edit crop", Kind::Quiet, Some(half)).clicked() {
            session.edit_cover(&cover.image);
        }
        if button(ui, "Remove cover", Kind::Quiet, Some(half)).clicked() {
            session.remove_cover();
        }
    });
}

fn show_crop_controls(
    ui: &mut Ui,
    session: &mut Session,
    pictures: &Pictures,
    boxes: &mut NumberBoxes,
) {
    let Some(cover) = session.cover().cloned() else { return };
    let image = pictures.aspect(&cover.image);
    ui.add_enabled_ui(image.is_some(), |ui| {
        let image = image.unwrap_or(1.0);
        ui.label(theme::strong("Shape"));
        let mut aspect = cover.crop.aspect();
        if choice(ui, "Shape", &mut aspect, &Aspect::ALL.map(|a| (a, a.label()))) {
            session.change_crop(|crop| crop.set_aspect(aspect, image));
        }
        let mut orientation = cover.crop.orientation();
        let ways = [Orientation::Landscape, Orientation::Portrait].map(|o| (o, o.label()));
        if choice(ui, "Direction", &mut orientation, &ways) {
            session.change_crop(|crop| crop.flip_orientation(image));
        }
        ui.add_space(SECTION_GAP - 8.0);

        let mut scale = cover.crop.area().width;
        if slider(ui, "Crop size", &mut scale, 25.0..=100.0, "%") {
            session.change_crop(|crop| crop.set_scale(scale, image));
        }
        ui.add_space(SECTION_GAP - 8.0);

        ui.label(theme::strong("Output size"));
        if let Some(crop) = session.crop_mut() {
            boxes.follow_cover(crop.output_size());
        }
        ui.horizontal(|ui| {
            let half = (ui.available_width() - 24.0) / 2.0;
            let wide = field(ui, "Cover width", &mut boxes.cover_width, "1600", "px", half);
            if wide.changed() {
                set_cover_side(session, boxes, true, image);
            }
            ui.label(theme::muted("×"));
            let tall = field(ui, "Cover height", &mut boxes.cover_height, "900", "px", half);
            if tall.changed() {
                set_cover_side(session, boxes, false, image);
            }
        });
        if let Some(problem) = boxes.cover_problem() {
            ui.label(egui::RichText::new(problem).size(13.0).color(theme::WARNING));
        }
    });
}

/// Applies one typed side. Only the other box is rewritten, so typing is never
/// interrupted.
fn set_cover_side(session: &mut Session, boxes: &mut NumberBoxes, is_width: bool, image: f64) {
    let typed = whole_number(if is_width { &boxes.cover_width } else { &boxes.cover_height });
    let mut accepted = false;
    if let Some(value) = typed {
        session.change_crop(|crop| {
            accepted = if is_width {
                crop.set_output_width(value, image)
            } else {
                crop.set_output_height(value, image)
            };
        });
    }
    boxes.cover_ok = accepted;
    if accepted && let Some(crop) = session.crop_mut() {
        boxes.cover_size = crop.output_size();
        if is_width {
            boxes.cover_height = boxes.cover_size.1.to_string();
        } else {
            boxes.cover_width = boxes.cover_size.0.to_string();
        }
    }
}

fn show_crop_actions(ui: &mut Ui, session: &mut Session, pictures: &Pictures, boxes: &NumberBoxes) {
    let full = ui.available_width();
    let is_ready = session.cover().is_some_and(|cover| pictures.aspect(&cover.image).is_some());
    ui.label(theme::muted("The cover is an extra file, made when you process the photos."));
    ui.add_enabled_ui(is_ready && boxes.cover_ok, |ui| {
        if button(ui, "Save cover", Kind::Primary, Some(full)).clicked() {
            session.save_cover();
        }
    });
    if button(ui, "Cancel", Kind::Quiet, Some(full)).clicked() {
        session.cancel_cover();
    }
}

fn show_batch_actions(ui: &mut Ui, session: &Session, run: &Run, actions: &mut Vec<Action>) {
    let full = ui.available_width();
    match run {
        Run::Working { finished, total, cancelling } => {
            ui.label(theme::strong(session.status.as_str()));
            progress(ui, *finished as f32 / (*total).max(1) as f32);
            ui.add_enabled_ui(!cancelling, |ui| {
                if button(ui, "Cancel", Kind::Quiet, Some(full)).clicked() {
                    actions.push(Action::Cancel);
                }
            });
        }
        Run::Done(summary) => {
            show_result(ui, summary, actions);
            if session.status != describe_result(summary) && !session.status.is_empty() {
                ui.label(theme::muted(session.status.as_str()));
            }
            if button(ui, "Process again", Kind::Primary, Some(full)).clicked() {
                actions.push(Action::Start);
            }
        }
        Run::Idle => {
            if !session.status.is_empty() {
                ui.label(theme::muted(session.status.as_str()));
            }
            let count = session.photos().len();
            let text = if count == 0 {
                "Process photos".into()
            } else {
                format!("Process {}", plural(count, "photo"))
            };
            if button(ui, &text, Kind::Primary, Some(full)).clicked() {
                actions.push(Action::Start);
            }
        }
    }
}

fn progress(ui: &mut Ui, part: f32) {
    let (track, response) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::new(egui::Role::ProgressIndicator);
        info.value = Some(f64::from(part) * 100.0);
        info
    });
    let shown = ui.ctx().animate_value_with_time(response.id, part, 0.15);
    ui.painter().rect_filled(track, 3.0, FIELD_HOVER);
    let done = Rect::from_min_size(track.min, vec2(track.width() * shown, track.height()));
    ui.painter().rect_filled(done, 3.0, ACCENT);
}

fn show_result(ui: &mut Ui, summary: &Summary, actions: &mut Vec<Action>) {
    if let Some(saved) = percent_saved(summary.input_bytes, summary.output_bytes) {
        let (text, color) = match saved {
            1.. => (format!("{saved}% smaller"), GOOD),
            0 => ("Same total size".to_string(), theme::TEXT),
            _ => (format!("{}% larger", -saved), theme::WARNING),
        };
        ui.label(theme::title(text).color(color));
        ui.label(theme::muted(format!(
            "{} → {}",
            file_size(summary.input_bytes),
            file_size(summary.output_bytes)
        )));
    }
    ui.label(describe_result(summary));
    if !summary.failures.is_empty() {
        let title = format!("{} could not be processed", plural(summary.failures.len(), "file"));
        egui::CollapsingHeader::new(egui::RichText::new(title).color(theme::WARNING))
            .default_open(summary.failures.len() <= 3)
            .show(ui, |ui| {
                ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                    for failure in &summary.failures {
                        let cover = if failure.is_cover { " (cover)" } else { "" };
                        let name = file_name(&failure.path);
                        ui.label(theme::muted(format!("{name}{cover}: {}", failure.message)))
                            .on_hover_text(failure.path.display().to_string());
                    }
                });
            });
    }
    let show = button(ui, "Show in Finder", Kind::Quiet, Some(ui.available_width()));
    if show.on_hover_text(summary.output_dir.display().to_string()).clicked() {
        actions.push(Action::ShowResults);
    }
}
