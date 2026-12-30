#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(windows, target_os = "macos"))]
mod model;
#[cfg(any(windows, target_os = "macos"))]
mod pipeline;
#[cfg(windows)]
mod preview;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod windows;

#[cfg(any(windows, target_os = "macos"))]
pub use model::{Rect, Settings};

#[cfg(windows)]
fn main() {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--preview")
    {
        preview::run();
        return;
    }
    app::run();
}

#[cfg(target_os = "macos")]
fn main() {
    macos::run();
}

#[cfg(not(any(windows, target_os = "macos")))]
fn main() {
    eprintln!("gifnotjif supports Windows and macOS.");
    std::process::exit(1);
}
