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
    let options = Options::new("kito").size(1180, 760).min_size(820, 520);
    cpui::run(options, app::Kito::new())?;
    Ok(())
}
