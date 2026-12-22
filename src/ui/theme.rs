//! Colours, type and spacing. Everything on screen takes its look from here.

use std::path::Path;
use std::sync::Arc;

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak,
    Margin, RichText, Stroke, TextStyle, Vec2,
};
use eframe::epaint::text::{FontInsert, FontPriority, InsertFontFamily, VariationCoords};

pub const BACKGROUND: Color32 = Color32::from_rgb(13, 13, 15);
pub const PANEL: Color32 = Color32::from_rgb(22, 22, 25);
pub const FIELD: Color32 = Color32::from_rgb(35, 35, 40);
pub const FIELD_HOVER: Color32 = Color32::from_rgb(46, 46, 52);
pub const RAISED: Color32 = Color32::from_rgb(66, 66, 74);
pub const LINE: Color32 = Color32::from_rgb(42, 42, 47);
pub const TEXT: Color32 = Color32::from_rgb(242, 242, 244);
pub const MUTED: Color32 = Color32::from_rgb(163, 163, 172);
pub const ACCENT: Color32 = Color32::from_rgb(255, 122, 69);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(255, 146, 101);
pub const ON_ACCENT: Color32 = Color32::from_rgb(33, 13, 4);
pub const GOOD: Color32 = Color32::from_rgb(92, 203, 143);
pub const WARNING: Color32 = Color32::from_rgb(255, 190, 92);

pub const PANEL_WIDTH: f32 = 312.0;
pub const PANEL_PADDING: i8 = 20;
pub const TITLE_BAR: f32 = 48.0;
pub const CONTROL_HEIGHT: f32 = 34.0;
pub const RADIUS: u8 = 8;

const SYSTEM_FONT: &str = "/System/Library/Fonts/SFNS.ttf";
const WIDE_FONT: &str = "/System/Library/Fonts/Supplemental/Arial Unicode.ttf";
const MEDIUM: &str = "medium";
const BOLD: &str = "bold";

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MEDIUM.into()))
}

pub fn heading(text: impl Into<String>) -> RichText {
    RichText::new(text).font(FontId::new(15.0, FontFamily::Name(BOLD.into()))).color(TEXT)
}

pub fn title(text: impl Into<String>) -> RichText {
    RichText::new(text).font(FontId::new(24.0, FontFamily::Name(BOLD.into()))).color(TEXT)
}

pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text).font(medium(14.0)).color(TEXT)
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).size(13.0).color(MUTED)
}

pub fn apply(context: &Context) {
    context.set_theme(egui::Theme::Dark);
    context.set_fonts(fonts());
    context.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(12.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, medium(14.0)),
            (TextStyle::Heading, FontId::new(15.0, FontFamily::Name(BOLD.into()))),
            (TextStyle::Monospace, FontId::proportional(14.0)),
        ]
        .into();
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(14.0, 8.0);
        style.spacing.interact_size = Vec2::new(36.0, CONTROL_HEIGHT);
        style.spacing.slider_rail_height = 4.0;
        // Stops at the ends, instead of stretching past them and springing back.
        style.spacing.scroll.kinetic.rubber_band = false;
        style.spacing.window_margin = Margin::same(12);
        style.interaction.selectable_labels = false;

        let visuals = &mut style.visuals;
        visuals.panel_fill = BACKGROUND;
        visuals.window_fill = PANEL;
        visuals.window_stroke = Stroke::new(1.0, LINE);
        visuals.extreme_bg_color = FIELD;
        visuals.text_edit_bg_color = Some(FIELD);
        visuals.override_text_color = None;
        visuals.weak_text_color = Some(MUTED);
        visuals.hyperlink_color = MUTED;
        visuals.selection.bg_fill = ACCENT.gamma_multiply(0.45);
        visuals.selection.stroke = Stroke::new(1.5, ACCENT);
        visuals.slider_trailing_fill = true;
        let states = &mut visuals.widgets;
        for (state, fill, text) in [
            (&mut states.noninteractive, PANEL, TEXT),
            (&mut states.inactive, FIELD, TEXT),
            (&mut states.hovered, FIELD_HOVER, TEXT),
            (&mut states.active, RAISED, TEXT),
            (&mut states.open, FIELD_HOVER, TEXT),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::NONE;
            state.fg_stroke = Stroke::new(1.0, text);
            state.corner_radius = CornerRadius::same(RADIUS);
            state.expansion = 0.0;
        }
        states.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    });
}

/// Uses the Mac's own font from disk, so none has to be bundled.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::empty();
    let Ok(bytes) = std::fs::read(SYSTEM_FONT) else { return FontDefinitions::default() };
    // Loaded once and used for as long as the app runs. Leaking it lets the
    // three weights share one copy.
    let bytes: &'static [u8] = bytes.leak();
    for (name, family, weight) in [
        ("regular", FontFamily::Proportional, 400.0),
        (MEDIUM, FontFamily::Name(MEDIUM.into()), 560.0),
        (BOLD, FontFamily::Name(BOLD.into()), 680.0),
    ] {
        let mut data = FontData::from_static(bytes);
        data.tweak =
            FontTweak { coords: VariationCoords::new([(b"wght", weight)]), ..FontTweak::default() };
        fonts.font_data.insert(name.into(), Arc::new(data));
        fonts.families.insert(family, vec![name.into()]);
    }
    fonts.families.insert(FontFamily::Monospace, vec!["regular".into()]);
    fonts
}

/// The system font has no Chinese, Japanese, Korean, Arabic or similar letters.
pub fn needs_wide_font(photo: &Path) -> bool {
    photo
        .to_string_lossy()
        .chars()
        .any(|letter| letter >= '\u{0590}' && !('\u{1E00}'..='\u{2BFF}').contains(&letter))
}

/// Adds those letters. The font is 20 MB, so it is only loaded for file names
/// that need it.
pub fn add_wide_font(context: &Context) {
    if let Ok(bytes) = std::fs::read(WIDE_FONT) {
        let families = [
            FontFamily::Proportional,
            FontFamily::Name(MEDIUM.into()),
            FontFamily::Name(BOLD.into()),
        ]
        .map(|family| InsertFontFamily { family, priority: FontPriority::Lowest });
        context.add_font(FontInsert::new("wide", FontData::from_owned(bytes), families.into()));
    }
}
