#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod model;
#[cfg(windows)]
mod pipeline;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use model::{Rect, Settings};

#[cfg(windows)]
fn main() {
    app::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!(
        "The native tray app currently supports Windows. See the README for macOS and Linux."
    );
    std::process::exit(1);
}
