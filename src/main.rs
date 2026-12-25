//! kito — a small, fast desktop HTTP client, rendered on the CPU.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod http;
mod model;

use cpui::Options;

fn main() -> Result<(), cpui::Error> {
    let options = Options::new("kito").size(1180, 760).min_size(820, 520);
    cpui::run(options, app::Kito::new())
}
