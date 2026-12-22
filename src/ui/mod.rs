//! Draws the window. Reads the session, and hands back what the user asked for.

mod crop_editor;
mod gallery;
mod panel;
pub mod theme;
mod widgets;

use std::collections::HashSet;
use std::path::PathBuf;

use eframe::egui::{
    self, Align, Frame, Key, KeyboardShortcut, Layout, Margin, Modifiers, Rect, Sense, Stroke,
    StrokeKind, Ui, ViewportCommand, vec2,
};

use crate::app::{Action, Pictures, Run, Session, Workers};
use crate::labels::plural;
use crate::settings::Settings;
use gallery::Gallery;
use panel::NumberBoxes;
use theme::{ACCENT, PANEL, PANEL_WIDTH, TITLE_BAR};
use widgets::{Icon, Kind, button, icon};

const ADD: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const WINDOW_BUTTONS: f32 = 92.0;

pub struct View {
    boxes: NumberBoxes,
    gallery: Gallery,
}

/// Lines the red, yellow and green buttons up with the app's own title bar.
pub fn place_window_buttons(ui: &Ui, frame: &eframe::Frame) {
    frame.set_traffic_lights_position(ui.ctx(), egui::Rangef::new(0.0, TITLE_BAR), 18.0);
}

impl View {
    pub fn new(settings: &Settings) -> Self {
        View { boxes: NumberBoxes::new(settings), gallery: Gallery::default() }
    }

    pub fn settings_problem(&self) -> Option<String> {
        self.boxes.problem()
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        session: &mut Session,
        pictures: &mut Pictures,
        workers: &Workers,
        run: &Run,
        finished: &HashSet<PathBuf>,
    ) -> Vec<Action> {
        let mut actions = Vec::new();
        let dropped: Vec<PathBuf> = ui.input(|input| {
            input.raw.dropped_files.iter().map(|file| file.path().to_path_buf()).collect()
        });
        if !dropped.is_empty() {
            actions.push(Action::Add(dropped));
        }
        if !run.is_working() && ui.input_mut(|input| input.consume_shortcut(&ADD)) {
            actions.push(Action::PickPhotos);
        }
        if session.is_editing_cover() {
            if ui.input(|input| input.key_pressed(Key::Escape)) {
                session.press_escape();
            }
            if let Some(aspect) = session.cover().and_then(|cover| pictures.aspect(&cover.image)) {
                session.fit_new_crop(aspect);
            }
            // Wakes up to take the "press Esc again" message away.
            ui.ctx().request_repaint_after_secs(1.0);
        } else {
            pictures.close_preview();
        }

        let side = egui::Panel::right("settings").exact_size(PANEL_WIDTH).resizable(false);
        side.frame(Frame::new().fill(PANEL)).show_separator_line(false).show(ui, |ui| {
            panel::show(ui, session, pictures, run, &mut self.boxes, &mut actions);
        });
        egui::CentralPanel::no_frame().frame(Frame::new().fill(theme::BACKGROUND)).show(ui, |ui| {
            show_title_bar(ui, session, run, &mut actions);
            if session.is_editing_cover() {
                crop_editor::show(ui, session, pictures, workers);
            } else if session.photos().is_empty() {
                show_empty(ui, session, &mut actions);
            } else {
                if let Some(notice) = &session.notice {
                    let margin = Margin { left: 16, right: 16, top: 0, bottom: 10 };
                    Frame::new().inner_margin(margin).show(ui, |ui| {
                        ui.label(egui::RichText::new(notice).color(theme::WARNING));
                    });
                }
                let locked = run.is_working();
                self.gallery.show(ui, session, pictures, workers, finished, locked, &mut actions);
            }
        });
        if ui.input(|input| !input.raw.hovered_files.is_empty()) {
            show_drop_hint(ui, run.is_working());
        }
        actions
    }
}

fn show_title_bar(ui: &mut Ui, session: &Session, run: &Run, actions: &mut Vec<Action>) {
    let (rect, bar) =
        ui.allocate_exact_size(vec2(ui.available_width(), TITLE_BAR), Sense::click_and_drag());
    if bar.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if bar.double_clicked() {
        let full = ui.input(|input| input.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!full));
    }
    if session.is_editing_cover() || session.photos().is_empty() {
        return;
    }
    let inner =
        Rect::from_min_max(rect.min + vec2(WINDOW_BUTTONS, 0.0), rect.max - vec2(16.0, 0.0));
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.add_enabled_ui(!run.is_working(), |ui| {
            if button(ui, "Add photos", Kind::Quiet, None)
                .on_hover_text("Add photos or folders (⌘O)")
                .clicked()
            {
                actions.push(Action::PickPhotos);
            }
            if button(ui, "Clear all", Kind::Quiet, None)
                .on_hover_text("Take every photo off the list")
                .clicked()
            {
                actions.push(Action::Clear);
            }
        });
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.label(theme::heading(plural(session.photos().len(), "photo")));
            let source = session.source_summary();
            ui.add(egui::Label::new(theme::muted(source.as_str())).truncate())
                .on_hover_text(source);
        });
    });
}

fn show_empty(ui: &mut Ui, session: &Session, actions: &mut Vec<Action>) {
    let space = ui.available_rect_before_wrap();
    let height = 300.0;
    let column = Rect::from_center_size(space.center() - vec2(0.0, 24.0), vec2(440.0, height));
    let mut ui = ui
        .new_child(egui::UiBuilder::new().max_rect(column).layout(Layout::top_down(Align::Center)));
    let (mark, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
    icon(ui.painter(), mark.center(), 64.0, Icon::Photos, ACCENT);
    ui.add_space(12.0);
    ui.label(theme::title("Drop photos or folders here"));
    let name = session.settings.output_name.trim();
    let name = if name.is_empty() { "Opti" } else { name };
    let text =
        format!("Smaller copies go in a new “{name}” folder.\nYour originals are never changed.");
    ui.add(egui::Label::new(theme::muted(text).size(14.0)).halign(Align::Center));
    ui.add_space(12.0);
    if button(&mut ui, "Choose photos or folders", Kind::Primary, Some(240.0)).clicked() {
        actions.push(Action::PickPhotos);
    }
    ui.add_space(4.0);
    ui.hyperlink_to(theme::muted("Made by ampnet (media)").size(12.5), "https://ampnet.media");
}

fn show_drop_hint(ui: &Ui, busy: bool) {
    let screen = ui.ctx().content_rect();
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop hint"));
    let painter = ui.ctx().layer_painter(layer);
    painter.rect_filled(screen, 0.0, egui::Color32::from_black_alpha(190));
    painter.rect_stroke(screen.shrink(14.0), 14.0, Stroke::new(3.0, ACCENT), StrokeKind::Inside);
    let text = if busy { "Wait for this batch to finish" } else { "Drop to add" };
    let font = egui::FontId::new(24.0, theme::medium(24.0).family);
    painter.text(screen.center(), egui::Align2::CENTER_CENTER, text, font, theme::TEXT);
}
