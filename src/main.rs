use eframe::egui::ViewportBuilder;
use rust_photopti::app::App;
use rust_photopti::settings::SettingsFile;

fn main() -> eframe::Result {
    let window = ViewportBuilder::default()
        .with_title("Rust-Photopti")
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([900.0, 620.0])
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false);
    let options = eframe::NativeOptions { viewport: window, ..Default::default() };
    // Files given on the command line are added at once, for example by `open`.
    let inputs = std::env::args_os().skip(1).map(Into::into).collect();
    eframe::run_native(
        "Rust-Photopti",
        options,
        Box::new(|creation| {
            let mut app = App::new(&creation.egui_ctx, SettingsFile::in_library());
            app.add(inputs);
            Ok(Box::new(app))
        }),
    )
}
