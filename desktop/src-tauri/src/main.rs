//! Binary entry point. All logic lives in the library crate so it can be unit-tested.

// Hide the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// Starts the desktop application.
fn main() {
    anilib_desktop_lib::run();
}
