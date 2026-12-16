//! Native mouse and keyboard controls for the bounded playback settings.

use gpui::{AnyElement, Context, KeyDownEvent, div, prelude::*, px, rgb};

use super::{
    Palette, WindowState,
    chrome::text_button,
    tuning_steps::{CACHE_GIB, CONNECTIONS, SEEK_SECONDS, Range, Step},
};

#[derive(Clone, Copy)]
pub(super) enum Setting {
    Connections,
    Cache,
    Seek,
}

impl Setting {
    fn range(self) -> Range {
        match self {
            Self::Connections => CONNECTIONS,
            Self::Cache => CACHE_GIB,
            Self::Seek => SEEK_SECONDS,
        }
    }

    fn current(self, state: &WindowState) -> u32 {
        match self {
            Self::Connections => u32::from(state.playback.stream_connections),
            Self::Cache => state.playback.video_cache_gb,
            Self::Seek => state.playback.seek_step,
        }
    }

    fn apply(self, state: &mut WindowState, step: Step, cx: &mut Context<WindowState>) {
        let Some(value) = self.range().edit(self.current(state), step) else {
            return;
        };
        match self {
            Self::Connections => state.playback.stream_connections = value as u8,
            Self::Cache => state.playback.video_cache_gb = value,
            Self::Seek => state.playback.seek_step = value,
        }
        state.save_preferences(cx);
    }
}

pub(super) fn stepper(
    state: &WindowState,
    setting: Setting,
    palette: Palette,
    cx: &Context<WindowState>,
) -> AnyElement {
    let (lower, raise, unit) = match setting {
        Setting::Connections => ("video-connections-lower", "video-connections-raise", ""),
        Setting::Cache => ("video-cache-lower", "video-cache-raise", " ГБ"),
        Setting::Seek => ("playback-seek-lower", "playback-seek-raise", " с"),
    };
    let value = setting.current(state);
    let range = setting.range();
    let button = |id, label, click| {
        let available = range.edit(value, click).is_some();
        text_button(id, label, palette)
            .when(!available, |d| d.text_color(rgb(palette.dim)))
            .on_click(cx.listener(move |state, _, _, cx| setting.apply(state, click, cx)))
            .on_key_down(cx.listener(move |state, event: &KeyDownEvent, _, cx| {
                let key = &event.keystroke;
                let modified = key.modifiers.alt || key.modifiers.control || key.modifiers.platform;
                let Some(step) = Step::from_key(key.key.as_str(), event.is_held, modified, click) else {
                    return;
                };
                cx.stop_propagation();
                setting.apply(state, step, cx);
            }))
    };
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(button(lower, "−", Step::Lower))
        .child(
            div().min_w(px(54.0)).text_center().child(format!("{value}{unit}"))
                .when(range.is_legacy(value), |d| {
                    d.child(div().text_xs().text_color(rgb(palette.dim)).child("Сохранено ранее"))
                }),
        )
        .child(button(raise, "+", Step::Raise))
        .into_any_element()
}
