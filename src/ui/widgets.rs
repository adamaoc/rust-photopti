//! The app's own controls. Each one tells VoiceOver what it is and what it does.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Rect, Response, Role, Sense, Shape, Stroke,
    StrokeKind, TextEdit, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use super::theme::{self, ACCENT, CONTROL_HEIGHT, FIELD, FIELD_HOVER, MUTED, RADIUS, RAISED, TEXT};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Quiet,
}

pub fn button(ui: &mut Ui, text: &str, kind: Kind, width: Option<f32>) -> Response {
    let height = if kind == Kind::Primary { 42.0 } else { CONTROL_HEIGHT };
    let font = theme::medium(if kind == Kind::Primary { 15.0 } else { 14.0 });
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, Color32::PLACEHOLDER);
    let width = width.unwrap_or(galley.size().x + 28.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));
    let lit = response.hovered() || response.is_pointer_button_down_on();
    let (fill, color) = match (kind, lit) {
        (Kind::Primary, false) => (ACCENT, theme::ON_ACCENT),
        (Kind::Primary, true) => (theme::ACCENT_HOVER, theme::ON_ACCENT),
        (Kind::Quiet, false) => (FIELD, TEXT),
        (Kind::Quiet, true) => (FIELD_HOVER, TEXT),
    };
    ui.painter().rect_filled(rect, RADIUS, fill);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    focus_ring(ui, &response, rect, f32::from(RADIUS));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn focus_ring(ui: &Ui, response: &Response, rect: Rect, radius: f32) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            radius + 2.0,
            Stroke::new(2.0, ACCENT),
            StrokeKind::Outside,
        );
    }
}

/// A row of choices where exactly one is on. Returns true when it changed.
pub fn choice<T: PartialEq + Copy>(
    ui: &mut Ui,
    name: &str,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), CONTROL_HEIGHT), Sense::hover());
    ui.painter().rect_filled(rect, RADIUS, FIELD);
    let inner = rect.shrink(3.0);
    let width = inner.width() / options.len() as f32;
    let mut changed = false;
    for (index, (option, label)) in options.iter().enumerate() {
        let left = inner.left() + width * index as f32;
        let part = Rect::from_min_size(pos2(left, inner.top()), vec2(width, inner.height()));
        let id = ui.scope_id().with((name, index));
        let response = ui.interact(part, id, Sense::click());
        if response.clicked() && *value != *option {
            *value = *option;
            changed = true;
        }
        let on = *value == *option;
        response.widget_info(|| {
            WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), on, format!("{name}: {label}"))
        });
        if on {
            ui.painter().rect_filled(part, RADIUS - 2, RAISED);
        }
        let color = if on || response.hovered() { TEXT } else { MUTED };
        let font = theme::medium(13.0);
        ui.painter().text(part.center(), Align2::CENTER_CENTER, label, font, color);
        focus_ring(ui, &response, part, f32::from(RADIUS) - 2.0);
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    changed
}

pub fn switch(ui: &mut Ui, on: &mut bool, label: &str, hint: &str) {
    let width = ui.available_width();
    let text =
        ui.painter().layout(label.to_string(), FontId::proportional(14.0), TEXT, width - 54.0);
    let hint =
        ui.painter().layout(hint.to_string(), FontId::proportional(12.5), MUTED, width - 54.0);
    let height = text.size().y + 2.0 + hint.size().y;
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::Switch, ui.is_enabled(), *on, label));

    let hint_top = rect.top() + text.size().y + 2.0;
    ui.painter().galley(rect.left_top(), text, TEXT);
    ui.painter().galley(pos2(rect.left(), hint_top), hint, MUTED);

    let track = Rect::from_min_size(pos2(rect.right() - 38.0, rect.top()), vec2(38.0, 22.0));
    let position = ui.ctx().animate_bool(response.id, *on);
    let off = if response.hovered() { RAISED } else { FIELD_HOVER };
    ui.painter().rect_filled(track, 11.0, off.lerp_to_gamma(ACCENT, position));
    let knob = egui::lerp(track.left() + 11.0..=track.right() - 11.0, position);
    ui.painter().circle_filled(pos2(knob, track.center().y), 8.0, Color32::WHITE);
    focus_ring(ui, &response, track, 11.0);
    response.on_hover_cursor(egui::CursorIcon::PointingHand);
}

/// A named text box, with an optional unit such as "px" at its right edge.
pub fn field(
    ui: &mut Ui,
    name: &str,
    text: &mut String,
    hint: &str,
    unit: &str,
    width: f32,
) -> Response {
    let response = ui.add(
        TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(width)
            .min_size(vec2(width, CONTROL_HEIGHT))
            .margin(vec2(10.0, 8.0))
            .align(Align2::LEFT_CENTER),
    );
    let enabled = ui.is_enabled();
    response.widget_info(|| {
        let mut info = WidgetInfo::text_edit(enabled, text.as_str(), text.as_str(), hint);
        info.label = Some(name.to_string());
        info
    });
    if !unit.is_empty() {
        let spot = response.rect.right_center() - vec2(10.0, 0.0);
        ui.painter().text(spot, Align2::RIGHT_CENTER, unit, FontId::proportional(13.0), MUTED);
    }
    response
}

/// A slider with its name and value on the line above.
pub fn slider(
    ui: &mut Ui,
    name: &str,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    unit: &str,
) -> bool {
    ui.horizontal(|ui| {
        ui.label(theme::strong(name));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(theme::strong(format!("{value:.0}{unit}")));
        });
    });
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = ui.available_width();
        ui.spacing_mut().interact_size.y = 22.0;
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.bg_fill = FIELD_HOVER;
        widgets.hovered.bg_fill = FIELD_HOVER;
        widgets.active.bg_fill = FIELD_HOVER;
        for state in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
            state.fg_stroke = Stroke::new(2.0, Color32::WHITE);
        }
        ui.visuals_mut().selection.bg_fill = ACCENT;
        let slider_range = range.clone();
        // egui rounds the value it is given and calls that a change. It gets a
        // copy, so only a move by the user counts.
        let before = value.round().clamp(*range.start(), *range.end());
        let mut now = before;
        let slider = egui::Slider::new(&mut now, range).show_value(false).step_by(1.0);
        let low = *slider_range.start();
        let part = |value: f64| ((value - low) / (slider_range.end() - low)) as f32;
        let response = ui.add(slider.handle_shape(egui::style::HandleShape::Circle));
        // The same circle egui uses, drawn over its own in white.
        let radius = response.rect.height() / 2.5;
        let track = response.rect.x_range().shrink(radius);
        let knob = pos2(egui::lerp(track.min..=track.max, part(now)), response.rect.center().y);
        ui.painter().circle_filled(knob, radius, Color32::WHITE);
        let enabled = ui.is_enabled();
        response.widget_info(|| WidgetInfo::slider(enabled, now, name));
        let moved = now != before;
        if moved {
            *value = now;
        }
        moved
    })
    .inner
}

#[derive(Clone, Copy)]
pub enum Icon {
    Close,
    Star { filled: bool },
    Tick,
    Photos,
}

pub fn icon(painter: &egui::Painter, center: egui::Pos2, size: f32, icon: Icon, color: Color32) {
    let half = size / 2.0;
    let stroke = Stroke::new((size / 9.0).clamp(1.5, 3.0), color);
    match icon {
        Icon::Close => {
            let arm = half * 0.62;
            painter.line_segment([center - Vec2::splat(arm), center + Vec2::splat(arm)], stroke);
            painter.line_segment([center + vec2(-arm, arm), center + vec2(arm, -arm)], stroke);
        }
        Icon::Tick => {
            let points = [vec2(-0.6, 0.05), vec2(-0.15, 0.5), vec2(0.65, -0.45)];
            painter.line(points.map(|point| center + point * half).to_vec(), stroke);
        }
        Icon::Star { filled } => {
            let points: Vec<_> = (0..10)
                .map(|index| {
                    let angle = std::f32::consts::PI * (index as f32 / 5.0 - 0.5);
                    let reach = if index % 2 == 0 { half } else { half * 0.46 };
                    center + Vec2::angled(angle) * reach
                })
                .collect();
            if filled {
                // A star is not convex, so it is filled as triangles.
                let mut mesh = egui::Mesh::default();
                mesh.colored_vertex(center, color);
                for point in &points {
                    mesh.colored_vertex(*point, color);
                }
                for index in 0..10 {
                    mesh.add_triangle(0, index + 1, (index + 1) % 10 + 1);
                }
                painter.add(Shape::mesh(mesh));
            }
            painter.add(Shape::closed_line(points, stroke));
        }
        Icon::Photos => {
            let back = Rect::from_center_size(
                center + vec2(half * 0.22, -half * 0.25),
                vec2(size * 0.86, size * 0.66),
            );
            let front = back.translate(vec2(-half * 0.44, half * 0.5));
            painter.rect_stroke(back, half * 0.2, stroke, StrokeKind::Middle);
            painter.rect(
                front,
                CornerRadius::same((half * 0.2) as u8),
                theme::BACKGROUND,
                stroke,
                StrokeKind::Middle,
            );
            let at = |x: f32, y: f32| front.lerp_inside(vec2(x, y));
            painter.line(
                vec![at(0.08, 0.82), at(0.36, 0.46), at(0.56, 0.7), at(0.7, 0.56), at(0.92, 0.82)],
                stroke,
            );
            painter.circle_stroke(at(0.72, 0.3), half * 0.1, stroke);
        }
    }
}
