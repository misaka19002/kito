//! kito — a small, fast desktop HTTP client, rendered on the CPU.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod http;
mod model;
mod shot;

use cpui::Options;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(job) = shot::Shot::from_args(&args)? {
        return job.render();
    }
    // The interface draws its own title bar: the window keeps its buttons (the traffic lights on
    // macOS) but the content extends into the strip they sit in, so the sidebar switch can share
    // their row the way winc puts it next to them.
    let options = Options::new("kito")
        .size(1180, 760)
        .min_size(820, 520)
        .integrated_title_bar(true);
    cpui::run(options, app::Kito::new())?;
    Ok(())
}
