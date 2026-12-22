use eframe::UserEvent;
use eframe::egui::ViewportBuilder;
use rust_photopti::app::{App, colors, finder};
use rust_photopti::settings::SettingsFile;
use winit::event_loop::EventLoop;

fn main() -> eframe::Result {
    let window = ViewportBuilder::default()
        .with_title("Rust-Photopti")
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([900.0, 620.0])
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false);
    let options = eframe::NativeOptions { viewport: window, ..Default::default() };
    // Files given on the command line are added at once.
    let inputs = std::env::args_os().skip(1).map(Into::into).collect();

    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    finder::listen();
    let mut app = eframe::create_native(
        "Rust-Photopti",
        options,
        Box::new(|creation| {
            colors::use_srgb();
            finder::connect(&creation.egui_ctx);
            let mut app = App::new(&creation.egui_ctx, SettingsFile::in_library());
            app.add(inputs);
            Ok(Box::new(app))
        }),
        &event_loop,
    );
    event_loop.run_app(&mut app)?;
    Ok(())
}
