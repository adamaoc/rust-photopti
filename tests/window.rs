//! Drives the whole app without a window, finding controls by the names that
//! VoiceOver reads out.

mod common;

use std::time::{Duration, Instant};

use common::TempDir;
use eframe::egui::{
    Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, Role, TouchPhase, pos2, vec2,
};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rust_photopti::app::App;
use rust_photopti::crop::CropBox;
use rust_photopti::imaging::{self, Format, Output};
use rust_photopti::settings::SettingsFile;

type Window = Harness<'static, App>;

fn open(settings: SettingsFile) -> Window {
    let mut window = Harness::builder()
        .with_size(vec2(1280.0, 820.0))
        .with_max_steps(60)
        .build_eframe(move |creation| App::new(&creation.egui_ctx, settings));
    window.run_steps(2);
    window
}

fn wait_for(window: &mut Window, label: &str) {
    let end = Instant::now() + Duration::from_secs(8);
    while window.query_all_by_label_contains(label).next().is_none() {
        assert!(
            Instant::now() < end,
            "never showed {label:?}, only {:?}",
            window
                .query_all_by(|node| node.label().is_some())
                .map(|node| node.accesskit_node().label())
                .collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(10));
        window.step();
    }
}

fn click(window: &mut Window, label: &str) {
    window.get_by_label(label).click();
    window.run_steps(3);
}

fn type_into(window: &mut Window, label: &str, text: &str) {
    window.get_by_role_and_label(Role::TextInput, label).focus();
    window.run_steps(2);
    window.key_press_modifiers(Modifiers::COMMAND, Key::A);
    window.run_steps(2);
    window.get_by_role_and_label(Role::TextInput, label).type_text(text);
    window.run_steps(2);
}

#[test]
fn resizes_a_folder_and_makes_a_cover() {
    let dir = TempDir::new("window-batch");
    dir.add("orientation-6.jpg", "hero.jpg");
    dir.add("quad.webp", "second.webp");
    dir.add("damaged.jpg", "zbroken.jpg");
    let mut window = open(SettingsFile::default());
    wait_for(&mut window, "Drop photos or folders here");

    window.state_mut().add(vec![dir.0.clone()]);
    wait_for(&mut window, "3 photos");
    type_into(&mut window, "Width", "60");
    click(&mut window, "Format: WebP");
    type_into(&mut window, "Rename", "trip");

    click(&mut window, "Make cover: hero.jpg");
    wait_for(&mut window, "Not saved yet");
    click(&mut window, "Shape: 1:1");
    type_into(&mut window, "Cover width", "300");
    click(&mut window, "Save cover");
    wait_for(&mut window, "1:1 landscape · 300 × 300 px");

    click(&mut window, "Process 3 photos");
    wait_for(&mut window, "Show in Finder");
    wait_for(&mut window, "2 photos done, 1 failed. Cover created.");
    wait_for(&mut window, "zbroken.jpg: ");

    let size = |name: &str| {
        let info = imaging::read_info(&dir.0.join("Opti").join(name)).unwrap();
        (info.width, info.height)
    };
    assert_eq!(size("trip-001.webp"), (60, 40));
    assert_eq!(size("trip-002.webp"), (60, 40));
    assert_eq!(size("cover-trip.webp"), (300, 300));
    assert_eq!(std::fs::read_dir(dir.0.join("Opti")).unwrap().count(), 3);

    click(&mut window, "Clear all");
    wait_for(&mut window, "Drop photos or folders here");
}

#[test]
fn a_bad_width_stops_the_batch() {
    let dir = TempDir::new("window-width");
    dir.add("quad.gif", "a.gif");
    let mut window = open(SettingsFile::default());
    window.state_mut().add(vec![dir.0.clone()]);
    wait_for(&mut window, "1 photo");
    type_into(&mut window, "Width", "0");
    click(&mut window, "Process 1 photo");
    wait_for(&mut window, "Enter a whole-number width");
    assert!(!dir.0.join("Opti").exists());
}

#[test]
fn photos_from_two_folders_ask_where_to_save() {
    let dir = TempDir::new("window-folders");
    dir.add("quad.gif", "one/a.gif");
    dir.add("quad.gif", "two/b.gif");
    let mut window = open(SettingsFile::default());
    window.state_mut().add(vec![dir.0.join("one"), dir.0.join("two")]);
    wait_for(&mut window, "2 photos");
    wait_for(&mut window, "Choose place…");
    click(&mut window, "Process 2 photos");
    wait_for(&mut window, "Choose where to save them.");

    click(&mut window, "Remove b.gif");
    assert!(window.query_by_label("Choose place…").is_none());
}

#[test]
fn the_crop_works_from_the_keyboard() {
    let dir = TempDir::new("window-keys");
    dir.add("orientation-1.jpg", "a.jpg");
    let mut window = open(SettingsFile::default());
    window.state_mut().add(vec![dir.0.clone()]);
    wait_for(&mut window, "1 photo");
    click(&mut window, "Make cover: a.jpg");
    wait_for(&mut window, "Cover crop area, 13% from left");
    window.run_steps(2);

    window.key_press(Key::ArrowRight);
    window.run_steps(3);
    wait_for(&mut window, "Cover crop area, 14% from left");
    window.key_press_modifiers(Modifiers::SHIFT, Key::ArrowLeft);
    window.run_steps(3);
    wait_for(&mut window, "Cover crop area, 9% from left");

    window.key_press(Key::Escape);
    window.run_steps(3);
    wait_for(&mut window, "Press Esc again");
    window.key_press(Key::Escape);
    window.run_steps(3);
    wait_for(&mut window, "No cover set.");

    click(&mut window, "Make cover: a.jpg");
    wait_for(&mut window, "Cover crop area");
    window.key_press(Key::Enter);
    window.run_steps(3);
    wait_for(&mut window, "Cover saved.");

    // Opening a saved cover is not a change, so one Esc is enough to leave.
    click(&mut window, "Edit cover crop for a.jpg");
    wait_for(&mut window, "Cover crop area");
    window.run_steps(3);
    window.key_press(Key::Escape);
    window.run_steps(3);
    wait_for(&mut window, "Edit cover crop for a.jpg");
}

#[test]
fn a_new_cover_starts_in_the_chosen_shape() {
    let dir = TempDir::new("window-shape");
    // One wide photo and one tall one.
    let wide = dir.add("orientation-1.jpg", "wide.jpg");
    let all = CropBox { x: 0.0, y: 0.0, width: 100.0, height: 100.0 };
    let plain =
        Output { format: Format::Jpeg, quality: 80, background: [255; 3], keep_metadata: false };
    let tall = imaging::convert_cover(&wide, all, (80, 160), &plain).unwrap();
    std::fs::write(dir.0.join("tall.jpg"), tall).unwrap();
    let mut window = open(SettingsFile::default());
    window.state_mut().add(vec![dir.0.clone()]);
    wait_for(&mut window, "2 photos");
    for name in ["wide.jpg", "tall.jpg"] {
        // Not a mouse click, because the photos move as their shapes load.
        window.get_by_label(&format!("Make cover: {name}")).click_accesskit();
        wait_for(&mut window, "Cover crop area");
        let shape = window.get_by_label_contains("Cover crop area").rect().aspect_ratio();
        assert!((shape - 16.0 / 9.0).abs() < 0.02, "{name} started at {shape}");
        window.key_press(Key::Escape);
        window.run_steps(3);
        window.key_press(Key::Escape);
        window.run_steps(3);
    }
}

#[test]
fn scrolling_stops_at_the_ends_without_a_bounce() {
    let dir = TempDir::new("window-scroll");
    for index in 0..60 {
        dir.add("orientation-1.jpg", &format!("{index:02}.jpg"));
    }
    let mut window = open(SettingsFile::default());
    window.state_mut().add(vec![dir.0.clone()]);
    wait_for(&mut window, "60 photos");
    wait_for(&mut window, "Remove 00.jpg");
    std::thread::sleep(Duration::from_millis(100));
    window.run_steps(3);
    let start = window.get_by_label("00.jpg").rect().top();

    // Two fingers on a trackpad, pulling down at the top, then far past the end.
    window.hover_at(pos2(400.0, 400.0));
    window.run_steps(1);
    let swipe = |window: &mut Window, phase, distance| {
        window.event(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, distance),
            phase,
            source: MouseWheelSource::Trackpad,
            modifiers: Modifiers::NONE,
        });
        window.run_steps(1);
    };
    swipe(&mut window, TouchPhase::Start, 0.0);
    for _ in 0..5 {
        swipe(&mut window, TouchPhase::Move, 80.0);
        assert_eq!(window.get_by_label("00.jpg").rect().top(), start);
    }
    for _ in 0..60 {
        swipe(&mut window, TouchPhase::Move, -200.0);
    }
    let end = window.get_by_label("59.jpg").rect().bottom();
    assert!((700.0..820.0).contains(&end), "the last photo ended at {end}");
    swipe(&mut window, TouchPhase::Move, -200.0);
    swipe(&mut window, TouchPhase::End, 0.0);
    window.run_steps(10);
    assert_eq!(window.get_by_label("59.jpg").rect().bottom(), end);
}

#[test]
fn photos_sent_from_finder_during_a_batch_are_added_after_it() {
    let dir = TempDir::new("window-finder");
    dir.add("orientation-1.jpg", "first/a.jpg");
    let later = dir.add("quad.gif", "second/b.gif");
    let mut window = open(SettingsFile::default());
    window.state_mut().open(vec![dir.0.join("first")]);
    wait_for(&mut window, "Process 1 photo");

    window.get_by_label("Process 1 photo").click_accesskit();
    // The batch has started, and its end is only noticed on a later step.
    window.step();
    window.state_mut().open(vec![later]);
    wait_for(&mut window, "b.gif");
    wait_for(&mut window, "2 photos");
    assert!(dir.0.join("first/Opti/a.jpg").exists());
}

/// VoiceOver presses a control without moving the pointer over it.
#[test]
fn photo_buttons_work_with_voiceover() {
    let dir = TempDir::new("window-voiceover");
    dir.add("orientation-1.jpg", "a.jpg");
    dir.add("quad.gif", "b.gif");
    let mut window = open(SettingsFile::default());
    window.state_mut().add(vec![dir.0.clone()]);
    wait_for(&mut window, "2 photos");
    window.get_by_label("Remove b.gif").click_accesskit();
    wait_for(&mut window, "Process 1 photo");
    window.get_by_label("Make cover: a.jpg").click_accesskit();
    wait_for(&mut window, "Cover crop area");
}

#[test]
fn settings_are_remembered() {
    let dir = TempDir::new("window-settings");
    let file = SettingsFile::at(dir.0.join("settings.json"));
    let mut window = open(file.clone());
    type_into(&mut window, "Width", "2048");
    click(&mut window, "Format: AVIF");
    click(&mut window, "Keep photo details");
    drop(window);
    let saved = file.load();
    assert_eq!((saved.width, saved.format.label(), saved.keep_metadata), (2048, "AVIF", true));
    let window = open(file);
    assert_eq!(
        window.get_by_role_and_label(Role::TextInput, "Width").value().as_deref(),
        Some("2048")
    );
}
