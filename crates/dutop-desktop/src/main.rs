#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use dutop_desktop::ui::Desktop;

fn main() {
    let mut args = std::env::args_os().skip(1);
    let argument = args.next();
    if argument.as_deref() == Some(std::ffi::OsStr::new("--version")) {
        println!("dutop-desktop {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if argument.as_deref() == Some(std::ffi::OsStr::new("--help")) {
        println!(
            "dutop-desktop [DIRECTORY]\nOpen the graphical disk usage explorer. Choose any root folder in the window."
        );
        return;
    }
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 860.0])
            .with_min_inner_size([920.0, 620.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    if let Err(error) = eframe::run_native(
        "dutop",
        options,
        Box::new(move |cc| Ok(Box::new(Desktop::new(cc, argument.map(Into::into))))),
    ) {
        eprintln!("Could not open dutop: {error}");
        rfd::MessageDialog::new()
            .set_title("dutop could not open")
            .set_description(error.to_string())
            .set_level(rfd::MessageLevel::Error)
            .show();
        std::process::exit(1);
    }
}
