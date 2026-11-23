//! Build script: generates Tauri context (config, capabilities, icons) at compile time.

/// Entry point of the build script; delegates everything to `tauri_build`.
fn main() {
    tauri_build::build()
}
