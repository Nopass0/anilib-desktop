//! Native download list with offline playback and cancellation.

use std::path::PathBuf;

use anilib_native::media::downloads::{DownloadRecord, DownloadStatus, read_index};
use gpui::{AnyElement, Context, Div, div, prelude::*, px, rgb};

use super::{Content, Palette, Route, WindowState, chrome::{icon, text_button}};

const VISIBLE_LIMIT: usize = 200;

/// Resolve the native application's index, never the Tauri application's store.
pub(super) fn data_dir() -> Option<PathBuf> {
    let absolute = |key| {
        std::env::var_os(key).map(PathBuf::from).filter(|directory| directory.is_absolute())
    };
    let root = if cfg!(target_os = "windows") {
        absolute("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        absolute("HOME").map(|dir| dir.join("Library").join("Application Support"))
    } else {
        absolute("XDG_DATA_HOME").or_else(|| absolute("HOME").map(|dir| dir.join(".local").join("share")))
    };
    root.map(|root| root.join("AniLibNative"))
}

impl WindowState {
    /// Load the native snapshot off the UI thread and ignore responses from previous navigations.
    pub(super) fn load_downloads(&mut self, generation: u64, cx: &mut Context<Self>) {
        self.content = Content::Loading;
        cx.notify();
        let task = self.runtime.spawn_blocking(|| match data_dir() {
            Some(path) => read_index(&path.join("downloads.json"), VISIBLE_LIMIT).map(Content::Downloads),
            None => return Content::Error("Не удалось определить папку данных AniLib Native."),
        }.unwrap_or(Content::Error("Не удалось прочитать список загрузок AniLib Native.")));
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |state, cx| {
                if state.generation == generation {
                    state.content = result.unwrap_or(Content::Error("Не удалось обновить загрузки."));
                    cx.notify();
                }
            });
        }).detach();
    }

    /// Render error, empty and populated download views using only the local snapshot.
    pub(super) fn downloads_page(&self, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let refresh = text_button("refresh-downloads", "Обновить", p)
            .on_click(cx.listener(|view, _, _, cx| {
                if !matches!(view.content, Content::Loading) {
                    view.load_route(cx);
                }
            }))
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, _, cx| {
                if !event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    if !matches!(view.content, Content::Loading) {
                        view.load_route(cx);
                    }
                }
            }));
        let intro = div().flex().justify_between().items_center().gap_2().flex_wrap()
            .child(div().flex().flex_col().gap_1()
                .child(div().text_size(px(21.0)).font_weight(gpui::FontWeight::BOLD).child("Загрузки"))
                .child(div().text_sm().text_color(rgb(p.muted)).child("Записи из локального хранилища AniLib Native")))
            .child(refresh);
        let mut body = div().flex().flex_col().gap_3().child(intro);
        match &self.content {
            Content::Downloads(snapshot) if snapshot.count != 0 => {
                let label = if snapshot.records.len() != snapshot.count {
                    format!("Показано {} из {} записей", snapshot.records.len(), snapshot.count)
                } else {
                    format!("Записей: {}", snapshot.count)
                };
                body = body.child(div().text_sm().text_color(rgb(p.muted)).child(label))
                    .children(snapshot.records.iter().map(|record| {
                        let row = download_row(record, p);
                        let id = record.id.clone();
                        match record.status {
                            DownloadStatus::Done => {
                                let request = Box::new(record.request.clone());
                                row.child(div().flex().child(text_button("download-play", "Смотреть", p)
                                    .on_click(cx.listener(move |s, _, w, cx| s.navigate(
                                        Route::Offline { id: id.clone(), request: request.clone() }, w, cx)))))
                            }
                            DownloadStatus::Downloading | DownloadStatus::Queued => {
                                row.child(div().flex().child(text_button("download-cancel", "Отменить", p)
                                    .on_click(cx.listener(move |s, _, _, cx| s.cancel_native_download(id.clone(), cx)))))
                            }
                            _ => row,
                        }.id(gpui::SharedString::from(record.id.clone()))
                    }));
            }
            Content::Downloads(_) => {
                body = body.child(download_panel(p).child("Загрузок пока нет")
                    .child(div().text_sm().text_color(rgb(p.muted))
                        .child("Скачайте серию или сезон со страницы тайтла.")));
            }
            Content::Error(message) => {
                body = body.child(download_panel(p).child(*message)
                    .child(div().text_sm().text_color(rgb(p.muted))
                        .child("Файл не изменён. Попробуйте обновить список.")));
            }
            _ => {
                body = body.child(download_panel(p).child("Читаем список загрузок…"));
            }
        }
        body.into_any_element()
    }

    fn cancel_native_download(&self, id: String, cx: &mut Context<Self>) {
        let media = self.media.clone();
        let generation = self.generation;
        let task = self.runtime.spawn(async move {
            if let Ok(manager) = media.manager().await { manager.cancel_download(&id); }
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        });
        cx.spawn(async move |weak, cx| {
            let _ = task.await;
            let _ = weak.update(cx, |s, cx| {
                if s.generation == generation { s.load_downloads(generation, cx); }
            });
        }).detach();
    }
}

fn download_panel(p: Palette) -> Div {
    div().flex().flex_col().gap_2().p_3().rounded(px(12.0))
        .bg(rgb(p.panel)).border_1().border_color(rgb(p.border))
}

/// Show only safe metadata: never render embedded URLs, paths, or raw worker errors.
fn download_row(record: &DownloadRecord, p: Palette) -> Div {
    let request = &record.request;
    let title = label(&request.title, 130, "Без названия");
    let episode = label(&request.episode_number, 18, "—");
    let team = label(&request.team, 48, "Неизвестная команда");
    let (status, color) = match record.status {
        DownloadStatus::Queued => ("В очереди", p.muted),
        DownloadStatus::Downloading => ("Загрузка", p.accent),
        DownloadStatus::Done => ("Готово по журналу", p.accent),
        DownloadStatus::Error => ("Ошибка", 0xff9aa8),
        DownloadStatus::Cancelled => ("Отменено", p.muted),
    };
    let quality = if request.quality > 0 { format!(" · {}p", request.quality) } else { String::new() };
    let progress = if record.total > 0 {
        format!("{} / {} · {}%", bytes_label(record.received), bytes_label(record.total), percent(record.received, record.total))
    } else if record.received > 0 {
        format!("{} · размер неизвестен", bytes_label(record.received))
    } else {
        "Размер не указан".to_owned()
    };

    let mut row = download_panel(p).child(div().flex().items_start().gap_3()
        .child(icon("downloads", color, 18.0))
        .child(div().min_w_0().flex_1().flex().flex_col().gap_1()
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD)
                .child(format!("{title} · серия {episode}")))
            .child(div().text_xs().text_color(rgb(p.muted)).child(format!("{team}{quality} · {progress}"))))
        .child(div().flex_none().text_xs().text_color(rgb(color)).child(status)));
    if record.total > 0 {
        let fraction = f32::from(percent(record.received, record.total)) / 100.0;
        row = row.child(div().ml(px(30.0)).h(px(4.0)).rounded_full().bg(rgb(p.control))
            .child(div().h_full().w(gpui::relative(fraction)).rounded_full().bg(rgb(color))));
    }
    row
}

fn label(text: &str, limit: usize, fallback: &str) -> String {
    let value: String = text.trim().chars().filter(|value| !value.is_control()).take(limit).collect();
    if value.is_empty() { fallback.into() } else { value }
}

fn percent(received: u64, total: u64) -> u8 {
    if total == 0 { 0 } else { (u128::from(received.min(total)) * 100 / u128::from(total)) as u8 }
}

fn bytes_label(amount: u64) -> String {
    let mut value = amount as f64;
    let mut unit = "Б";
    for next in ["КиБ", "МиБ", "ГиБ", "ТиБ", "ПиБ", "ЭиБ"] {
        if value < 1024.0 { break; }
        value /= 1024.0;
        unit = next;
    }
    if unit == "Б" { format!("{amount} {unit}") } else { format!("{value:.1} {unit}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_progress_without_overflow_and_hides_controls() {
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(u64::MAX, 10), 100);
        assert_eq!(percent(1, 4), 25);
        assert_eq!(bytes_label(1), "1 Б");
        assert_eq!(bytes_label(1536), "1.5 КиБ");
        assert_eq!(label(" \n", 10, "—"), "—");
        assert_eq!(label("А\u{1b}БВ", 2, "—"), "АБ");
    }
}
