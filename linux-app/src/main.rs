mod app;
mod care;
mod engine;
mod explorer;
mod helper;
mod home;
mod layout;
mod prefs;
mod rescan;
mod trash;
mod ui;
mod viz;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--helper-scan") {
        helper::run(&args);
        return;
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([860.0, 600.0])
            .with_title("DiamondDisk"),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "DiamondDisk",
        options,
        Box::new(|cc| Ok(Box::new(app::DiamondApp::new(cc)))),
    );
}
