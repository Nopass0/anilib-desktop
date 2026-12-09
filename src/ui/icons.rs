//! Compact line icons. GPUI colors the mask with the current theme.
pub const NAMES: &[&str] = &[
    "home", "catalog", "lists", "stats", "moments", "clips", "downloads", "settings",
    "filter", "sort", "ascending", "descending", "calendar", "star", "layers", "status",
    "tags", "reset", "check", "exclude",
    "account", "search", "back", "forward", "dice", "keyboard", "spark", "theme", "minimize", "maximize", "restore", "close",
];

pub fn asset(name: &str) -> Option<String> {
    let d = match name {
        "filter" => "M4 5h16l-6 7v6l-4 2v-8Z",
        "sort" => "M4 6h16M4 12h11M4 18h6",
        "ascending" => "M12 19V5m-5 5 5-5 5 5",
        "descending" => "M12 5v14m-5-5 5 5 5-5",
        "calendar" => "M5 6h14v14H5ZM8 4v4m8-4v4M5 11h14",
        "star" => "m12 3 2.7 5.5 6.1.9-4.4 4.3 1 6.1-5.4-2.9-5.4 2.9 1-6.1-4.4-4.3 6.1-.9Z",
        "layers" => "m12 4 8 4-8 4-8-4 8-4ZM4 12l8 4 8-4M4 16l8 4 8-4",
        "status" => "M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16Zm0 4v4l2.5 1.5",
        "tags" => "M4 5h8l8 8-7 7-9-9ZM8 9h.1",
        "reset" => "M5 11a7 7 0 1 1 2 6M5 5v6h6",
        "check" => "m5 12 4 4 10-10",
        "exclude" => "M6 12h12",
        "home" => "M3 11 12 4l9 7M5 10v10h5v-6h4v6h5V10",
        "catalog" => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18ZM15.5 8.5l-2 5-5 2 2-5 5-2Z",
        "lists" => "M5 4v16M9 5v15M13 4v16m3-15 4 14",
        "stats" => "M4 20h16M6 16v-5M12 16V5M18 16V8",
        "moments" => "M6 19V6a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v13l-6-4-6 4Zm4-9 1.5 1.5L14 9",
        "clips" => "M4 10h16v9H4zm0 0 1.5-5h14L21 10M8 6l-1 4m6-4-1 4m6-4-1 4",
        "downloads" => "M12 4v11m-4-4 4 4 4-4M5 16v4h14v-4",
        "settings" => "M5 6h14M5 12h14M5 18h14M9 4v4m6 2v4m-5 2v4",
        "account" => "M12 5a4 4 0 1 0 0 8 4 4 0 0 0 0-8ZM5 20v-1a4 4 0 0 1 4-4h6a4 4 0 0 1 4 4v1",
        "search" => "M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13Zm5 11.5 4.5 4.5",
        "back" => "M20 12H4m6-6-6 6 6 6",
        "forward" => "M4 12h16m-6-6 6 6-6 6",
        "dice" => "M5 8h10v11H5ZM9 5l6-3 6 8-4 4M8 11h.1m4 5h.1m4-10h.1m2 4h.1",
        "keyboard" => "M3 6h18v12H3ZM6 10h.1m4 0h.1m4 0h.1m4 0h.1M7 14h10",
        "spark" => "m12 3 2.5 6.5L21 12l-6.5 2.5L12 21l-2.5-6.5L3 12l6.5-2.5L12 3Z",
        "theme" => "M21 13a9 9 0 0 1-10-10A9 9 0 1 0 21 13Z",
        "minimize" => "M5 12h14",
        "maximize" => "M6 6h12v12H6Z",
        "restore" => "M9 6h9v9M6 9h9v9H6Z",
        "close" => "m6 6 12 12M18 6 6 18",
        _ => return None,
    };
    Some(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{d}" fill="none" stroke="white" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    ))
}
