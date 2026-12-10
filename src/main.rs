use std::{path::PathBuf, sync::Arc};

use anilib_native::{catalog, net::ApiConfig};
use gpui::{App, Application};

mod native_fonts;
mod signin;
mod ui;

/// Locate a cache reserved for the native client's public responses, never the old session.
pub(crate) fn public_cache_dir() -> Option<PathBuf> {
    fn absolute_var(key: &str) -> Option<PathBuf> {
        std::env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    }
    let root = if cfg!(target_os = "windows") {
        absolute_var("LOCALAPPDATA").map(|p| p.join("Cache"))
    } else if cfg!(target_os = "macos") {
        absolute_var("HOME").map(|p| p.join("Library").join("Caches"))
    } else {
        absolute_var("XDG_CACHE_HOME").or_else(|| absolute_var("HOME").map(|p| p.join(".cache")))
    };
    root.map(|p| p.join("AniLibNative").join("public-api-v5"))
}

/// Launch the native shell with one bounded background runtime.
fn main() {
    #[cfg(windows)]
    configure_windows_renderer();
    let setup = (|| -> Result<_, Box<dyn std::error::Error>> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let api = catalog::anonymous_with_cache(ApiConfig::default(), public_cache_dir())?;
        Ok((Arc::new(runtime), api))
    })();
    match setup {
        Ok((runtime, api)) => Application::new().with_assets(ui::Assets).run(move |cx: &mut App| {
            native_fonts::register(cx);
            ui::open(cx, runtime, api);
        }),
        Err(error) => eprintln!("Could not initialize AniLib: {error}"),
    }
}

#[cfg(windows)]
fn configure_windows_renderer() {
    // GPUI 0.2.2 installs a topmost DirectComposition tree over child HWNDs.
    // An HWND-backed DXGI swap chain still renders GPUI on Direct3D and lets
    // the Media Foundation child present its frames above the page.
    // SAFETY: Called at process startup before Tokio or GPUI creates threads.
    unsafe { std::env::set_var("GPUI_DISABLE_DIRECT_COMPOSITION", "1") };
}
