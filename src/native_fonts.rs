//! Bundled typography shared with the Tauri shell; requires neither system installation nor network.

use std::borrow::Cow;

use gpui::{App, Global};

const ONEST: &str = "Onest";
const SYSTEM: &str = ".SystemUIFont";
const FACES: [&[u8]; 3] = [
    include_bytes!("../assets/fonts/Onest-Regular.ttf"),
    include_bytes!("../assets/fonts/Onest-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Onest-Bold.ttf"),
];

struct UiFont(&'static str);

impl Global for UiFont {}

/// Register the bundled Onest faces once, before constructing the first window.
///
/// The argument is the GPUI application whose platform text system will own the fonts.
/// If the platform cannot load or enumerate Onest, the shell keeps its system UI font.
pub(crate) fn register(app: &mut App) {
    if app.try_global::<UiFont>().is_some() {
        return;
    }
    let text = app.text_system();
    let selection = match text.add_fonts(FACES.into_iter().map(Cow::Borrowed).collect()) {
        Ok(()) if text.all_font_names().iter().any(|name| name == ONEST) => ONEST,
        _ => SYSTEM,
    };
    app.set_global(UiFont(selection));
}

/// Return the font family selected at startup, or the default platform UI font.
pub(crate) fn family(app: &App) -> &'static str {
    app.try_global::<UiFont>().map_or(SYSTEM, |font| font.0)
}
