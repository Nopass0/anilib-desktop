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

// The Settings-only fixture is a debug Windows opt-in. A bad/missing
// loopback port must fail that fixture, never fall back to production.
#[cfg(any(test, all(windows, debug_assertions)))]
fn settings_pair_base(port: Option<&str>) -> Option<String> {
    let text = port?;
    let number: u16 = text.parse().ok()?;
    if number <= 1024 || text != number.to_string() { return None; }
    Some(format!("http://127.0.0.1:{number}"))
}

#[cfg(all(windows, debug_assertions))]
fn settings_pair_api(mut config: ApiConfig) -> std::io::Result<ApiConfig> {
    match std::env::var_os("ANILIB_SETTINGS_PAIR_CAPTURE") {
        None => return Ok(config),
        Some(flag) if flag.as_os_str() == std::ffi::OsStr::new("1") => {}
        Some(_) => return Err(std::io::Error::other("Invalid Settings fixture opt-in")),
    }
    config.base_url = settings_pair_base(std::env::var("ANILIB_SETTINGS_PAIR_PORT").ok().as_deref())
        .ok_or_else(|| std::io::Error::other("Settings fixture requires an exact local loopback port"))?;
    config.retries = 0;
    config.timeout = std::time::Duration::from_secs(2);
    Ok(config)
}

#[cfg(test)]
#[test]
fn settings_pair_base_accepts_only_canonical_ephemeral_port() {
    assert_eq!(settings_pair_base(Some("38471")).as_deref(), Some("http://127.0.0.1:38471"));
    for bad in [None, Some("1024"), Some("65536"), Some("+38471"), Some("038471"),
                Some("38471 "), Some("127.0.0.1:38471"), Some("https://example.invalid")] {
        assert!(settings_pair_base(bad).is_none());
    }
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
        let config = ApiConfig::default();
        #[cfg(all(windows, debug_assertions))]
        let config = settings_pair_api(config)?;
        let api = catalog::anonymous_with_cache(config, public_cache_dir())?;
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
