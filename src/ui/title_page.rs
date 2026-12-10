//! Native title detail and episode navigation.

use std::collections::BTreeMap;

use anilib_native::{api::models::{BookmarkFolder, Episode, UserBookmarkRef}, catalog};
use gpui::{AnyElement, Context, Div, FontWeight, Window, div, img, linear_color_stop, linear_gradient, prelude::*, px, rgb};

use super::{Content, Palette, Route, Section, WindowState, chrome::{icon, text_button}};

pub(super) enum TitleLists {
    Closed,
    Loading,
    Ready { folders: Vec<BookmarkFolder>, current: Option<UserBookmarkRef> },
    Failed(&'static str),
}

const EPISODE_RENDER_LIMIT: usize = 400;

pub(super) fn sort_episodes(rows: &mut [Episode]) {
    fn number(value: &str) -> f64 {
        value.trim().parse().ok().filter(|value: &f64| value.is_finite()).unwrap_or(f64::INFINITY)
    }
    rows.sort_by(|left, right| {
        number(&left.season).total_cmp(&number(&right.season))
            .then_with(|| number(&left.number).total_cmp(&number(&right.number)))
            .then_with(|| left.id.cmp(&right.id))
    });
}

/// Group episodes by season; preserve feed order within each season, including specials.
fn episode_sections(rows: &[Episode]) -> Vec<(&str, Vec<&Episode>)> {
    let mut sections = BTreeMap::<&str, Vec<&Episode>>::new();
    for row in rows.iter().take(EPISODE_RENDER_LIMIT) {
        sections.entry(row.season.trim()).or_default().push(row);
    }
    let mut sections: Vec<_> = sections.into_iter().collect();
    sections.sort_by(|(left, _), (right, _)| {
        match (left.parse::<u32>(), right.parse::<u32>()) {
            (Ok(left), Ok(right)) => left.cmp(&right),
            (Ok(_), Err(_)) => std::cmp::Ordering::Less,
            (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
            (Err(_), Err(_)) => left.cmp(right),
        }
    });
    sections
}

/// Return clean, optional metadata for a label or chip.
fn label(raw: &str) -> Option<&str> {
    let s = raw.trim();
    (!s.is_empty()).then_some(s)
}

fn panel(p: Palette) -> Div {
    div().min_w_0().flex().flex_col().gap_3().rounded(px(14.0)).p_4()
        .bg(rgb(p.panel)).border_1().border_color(rgb(p.border))
}

fn chip(icon_name: &'static str, text: String, p: Palette) -> Div {
    div().flex().items_center().gap_1().rounded_full().py_1().px_2()
        .bg(rgb(p.control)).border_1().border_color(rgb(p.border))
        .child(icon(icon_name, p.accent, 14.0))
        .child(div().min_w_0().text_xs().child(text))
}

fn section_label(glyph: &'static str, caption: String, p: Palette) -> Div {
    div().flex().items_center().gap_2()
        .child(icon(glyph, p.accent, 17.0))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(caption))
}

impl WindowState {
    fn download_title(&mut self, episode_id: Option<i64>, window: &mut Window, cx: &mut Context<Self>) {
        if self.title_queueing { return; }
        let Some(api) = self.account.read(cx).api().cloned() else {
            self.navigate(Route::section(Section::Account), window, cx);
            return;
        };
        let Content::Title(title) = &self.content else { return; };
        let Ok(episodes) = &title.episodes else { return; };
        let selected = episodes.iter().filter(|ep| ep.id > 0 && episode_id.is_none_or(|id| ep.id == id))
            .cloned().collect::<Vec<_>>();
        if selected.is_empty() { return; }
        let total = selected.len();
        let title = title.detail.base.clone();
        let media = self.media.clone();
        let quality = self.playback.quality;
        let generation = self.generation;
        self.title_queueing = true;
        self.title_download_status = Some("Подготавливаем загрузки…".into());
        let task = self.runtime.spawn(async move { media.queue_downloads(&api, &title, selected, quality).await });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |state, cx| {
                if state.generation != generation { return; }
                state.title_queueing = false;
                state.title_download_status = Some(match result {
                    Ok(Ok(count)) => format!("В очереди загрузок: {count} из {total}"),
                    _ => "Не удалось поставить серии в очередь загрузок.".into(),
                });
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn title_list_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.title_lists, TitleLists::Loading) { return; }
        if matches!(self.title_lists, TitleLists::Ready { .. }) {
            self.title_lists = TitleLists::Closed;
            cx.notify();
            return;
        }
        let Some(api) = self.account.read(cx).api().cloned() else {
            self.navigate(Route::section(Section::Account), window, cx);
            return;
        };
        let Content::Title(title) = &self.content else { return; };
        let id = title.detail.base.id;
        let generation = self.generation;
        self.title_lists = TitleLists::Loading;
        let task = self.runtime.spawn(async move { tokio::join!(api.folders(), api.title_bookmark(id)) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |state, cx| {
                if state.generation != generation || !matches!(state.title_lists, TitleLists::Loading) { return; }
                state.title_lists = match result {
                    Ok((Ok(folders), Ok(current))) => TitleLists::Ready { folders, current },
                    _ => TitleLists::Failed("Не удалось загрузить списки."),
                };
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn change_title_list(&mut self, folder: Option<i64>, cx: &mut Context<Self>) {
        let TitleLists::Ready { current, .. } = &self.title_lists else { return; };
        let Some(api) = self.account.read(cx).api().cloned() else { return; };
        let Content::Title(title) = &self.content else { return; };
        let id = title.detail.base.id;
        let slug = title.detail.base.slug_url.clone();
        let bookmark = current.as_ref().map(|item| item.id);
        let generation = self.generation;
        self.title_lists = TitleLists::Loading;
        let task = self.runtime.spawn(async move {
            match (folder, bookmark) {
                (Some(folder), _) => api.set_bookmark(&slug, folder).await?,
                (None, Some(bookmark)) => api.remove_bookmark(bookmark).await?,
                (None, None) => {}
            }
            let (folders, current) = tokio::try_join!(api.folders(), api.title_bookmark(id))?;
            Ok::<_, anilib_native::error::AppError>((folders, current))
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |state, cx| {
                if state.generation != generation || !matches!(state.title_lists, TitleLists::Loading) { return; }
                state.title_lists = match result {
                    Ok(Ok((folders, current))) => TitleLists::Ready { folders, current },
                    _ => TitleLists::Failed("Не удалось изменить список."),
                };
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn play_title(&mut self, episode_id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Content::Title(title) = &self.content else { return; };
        self.navigate(Route::Watch {
            title: Box::new(title.detail.base.clone()), episode_id, start: None,
        }, window, cx);
    }

    /// Render title details from the loaded route; stack metadata on compact windows.
    ///
    /// `window` supplies the current viewport and `cx` binds navigation on the Back button.
    pub(super) fn title_page(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let back = text_button("details-back", "← Назад", p)
            .on_click(cx.listener(|s, _, w, cx| s.history_go(false, w, cx)))
            .on_key_down(cx.listener(|s, event: &gpui::KeyDownEvent, w, cx| {
                if !event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    s.history_go(false, w, cx);
                }
            }));
        let root = div().flex().flex_col().gap_4();
        let Content::Title(title) = &self.content else {
            return root.child(div().flex().child(back)).child(self.message_for_content(cx)).into_any_element();
        };
        let data = &title.detail;
        let base = &data.base;
        let name = catalog::localized(base);
        let compact = f32::from(window.viewport_size().width) < 990.0;
        let score = base.rating.as_ref().and_then(|value|
            label(&value.average_formated).or_else(|| label(&value.average)))
            .filter(|value| value.replace(',', ".").parse::<f32>().is_ok_and(|n| n > 0.0 && n <= 10.0));
        let attributes = [
            ("layers", base.kind.as_ref().and_then(|v| label(&v.label))),
            ("status", base.status.as_ref().and_then(|v| label(&v.label))),
            ("info", base.age_restriction.as_ref().and_then(|v| label(&v.label))),
            ("calendar", base.release_date_string.as_deref().and_then(label)),
        ];
        let genres = data.genres.iter().filter_map(|v| label(&v.name)).take(32);
        let studios = data.publisher.iter().filter_map(|v|
            v.rus_name.as_deref().and_then(label).or_else(|| label(&v.name)))
            .take(8).collect::<Vec<_>>();
        let alt = base.eng_name.as_deref().and_then(label).or_else(|| label(&base.name)).filter(|alt| *alt != name);
        let cover = super::posters::title_url(base);
        let art = cover.and_then(|url| self.posters.images.get(url))
            .or_else(|| super::posters::catalog_url(base).and_then(|url| self.posters.images.get(url)))
            .cloned();
        let backdrop = cover.and_then(|url| self.posters.soft_heroes.get(url)).cloned();
        let first = title.episodes.as_ref().ok().and_then(|rows| rows.iter().find(|episode| episode.id > 0));
        let hero_width = if compact { 176.0 } else { 260.0 };
        let hero = panel(p).relative().overflow_hidden().min_h(px(hero_width * 1.5 + 56.0))
            .rounded(px(24.0)).flex_row().items_start().gap(px(28.0)).p(px(28.0))
            .bg(linear_gradient(118.0, linear_color_stop(rgb(p.hero_start), 0.0),
                linear_color_stop(rgb(p.hero_end), 1.0)))
            .when_some(backdrop, |hero, art| hero.child(img(art).absolute().inset_0().size_full()
                .object_fit(gpui::ObjectFit::Fill).rounded(px(24.0)).opacity(0.65)))
            .when(cover.is_some(), |hero| hero.child(div().relative().w(px(hero_width)).h(px(hero_width * 1.5))
                .rounded(px(12.0)).overflow_hidden().flex_none().bg(rgb(p.control))
                .when_some(art, |frame, art| frame.child(img(art).size_full().rounded(px(12.0))
                    .object_fit(gpui::ObjectFit::Fill)))))
            .child(div().relative().min_w_0().flex_1().flex().flex_col().gap_3()
            .child(div().flex().flex_wrap().gap_2()
                .children(attributes.into_iter().filter_map(|(glyph, text)| text.map(|text| chip(glyph, text.to_owned(), p)))))
            .child(div().text_size(px(if compact { 25.0 } else { 36.0 }))
                .font_weight(FontWeight::BOLD).child(name.to_owned()))
            .when_some(alt, |this, original|
                this.child(div().text_size(px(16.0)).text_color(rgb(p.muted)).child(original.to_owned())))
            .child(div().flex().items_center().gap_3()
                .when_some(score, |row, score| row.child(div().flex().items_center().gap_1()
                    .child(icon("star-filled", 0xffcb61, 18.0))
                    .child(div().text_lg().font_weight(FontWeight::BOLD).child(score.to_owned()))))
                .when(!studios.is_empty(), |row| row.child(div().text_color(rgb(p.muted)).child(studios.join(", "))))
                .when_some(title.episodes.as_ref().ok(), |row, episodes| {
                    row.child(div().text_color(rgb(p.muted)).child(format!("Серии · {}", episodes.len())))
                }))
            .child(div().flex().flex_wrap().gap_2().children(genres.map(|genre| chip("tags", genre.into(), p))))
            .child(div().flex().flex_wrap().gap_2().items_center().when_some(first, |actions, episode| {
                let id = episode.id;
                actions.child(div().id("title-watch").tab_stop(true).cursor_pointer()
                    .h(px(40.0)).flex().items_center().gap_2().px_4().rounded_md()
                    .font_weight(FontWeight::SEMIBOLD).bg(rgb(p.text)).text_color(rgb(p.background))
                    .hover(|button| button.bg(rgb(p.accent))).focus(|button| button.bg(rgb(p.accent)))
                    .child(icon("play-filled", p.background, 16.0)).child("Смотреть")
                    .on_click(cx.listener(move |s, _, w, cx| s.play_title(id, w, cx)))
                    .on_key_down(cx.listener(move |s, event: &gpui::KeyDownEvent, w, cx| {
                        if !event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            cx.stop_propagation();
                            s.play_title(id, w, cx);
                        }
                    })))
            })
                .child(text_button("title-lists", "В список", p).h(px(40.0)).gap_2()
                    .child(icon("lists", p.accent, 16.0))
                    .on_click(cx.listener(|s, _, w, cx| s.title_list_menu(w, cx))))
                .when(first.is_some(), |actions| actions.child(text_button("title-download-season", "Скачать сезон", p)
                    .h(px(40.0)).gap_2().child(icon("downloads", p.text, 16.0))
                    .when(!self.title_queueing, |button| button.on_click(cx.listener(|s, _, w, cx| s.download_title(None, w, cx))))
                    .when(self.title_queueing, |button| button.opacity(0.55).tab_stop(false)))))
            .when_some(self.title_download_status.clone(), |info, status| {
                info.child(div().text_sm().text_color(rgb(p.muted)).child(status))
            })
            .when_some(match &self.title_lists {
                TitleLists::Closed => None,
                TitleLists::Loading => Some(div().text_color(rgb(p.muted)).child("Загружаем списки…")),
                TitleLists::Failed(error) => Some(div().text_color(rgb(p.muted)).child(*error)),
                TitleLists::Ready { folders, current } => Some(div().flex().flex_wrap().gap_2()
                    .when(folders.is_empty(), |row| row.child("Списков пока нет."))
                    .children(folders.iter().map(|folder| {
                        let id = folder.id;
                        let selected = current.as_ref().is_some_and(|item| item.status == id);
                        div().id(("title-list", id as usize)).tab_stop(true).cursor_pointer().px_2().py_1()
                            .bg(rgb(p.control)).rounded_md().hover(|button| button.bg(rgb(p.hover)))
                            .when(selected, |button| button.text_color(rgb(p.accent)))
                            .child(folder.name.clone())
                            .on_click(cx.listener(move |s, _, _, cx| s.change_title_list(Some(id), cx)))
                    }))
                    .when(current.is_some(), |row| row.child(text_button("title-remove-bookmark", "Убрать из списка", p)
                        .on_click(cx.listener(|s, _, _, cx| s.change_title_list(None, cx)))))),
            }, |info, menu| info.child(menu))
            .when_some(label(&data.description), |info, description| {
                info.child(div().text_size(px(16.0)).line_height(px(27.0)).text_color(rgb(p.muted))
                    .child(description.replace("<br>", "\n").replace("<i>", "").replace("</i>", "")))
            }));

        let caption = title.episodes.as_ref().map_or_else(|_| "Эпизоды".to_owned(), |rows| format!("Эпизоды · {}", rows.len()));
        let mut episodes = panel(p).child(section_label("layers", caption, p));
        let available = (f32::from(window.viewport_size().width) - 135.0).max(260.0);
        let columns = ((available + 12.0) / 264.0).floor().max(1.0);
        let preview_width = ((available - (columns - 1.0) * 12.0) / columns).floor();
        match &title.episodes {
            Err(_) => { episodes = episodes.child(div().text_sm().text_color(rgb(p.muted)).child("Не удалось загрузить эпизоды.")); }
            Ok(rows) if rows.is_empty() => { episodes = episodes.child(div().text_sm().text_color(rgb(p.muted)).child("Пока нет доступных эпизодов.")); }
            Ok(rows) => {
                let count = rows.len();
                for (season, entries) in episode_sections(rows) {
                    let heading = if season.is_empty() { "Без номера сезона".into() } else { format!("Сезон {season}") };
                    episodes = episodes.child(div().text_sm().font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.accent)).child(heading));
                    let mut grid = div().flex().flex_wrap().gap(px(12.0));
                    for episode in entries {
                        let number = label(&episode.number).unwrap_or("—");
                        let id = episode.id;
                        let row = div().min_w_0().flex().flex_col().gap_2().rounded(px(12.0)).overflow_hidden()
                            .child(self.episode_preview(id, number, preview_width, p))
                            .child(div().flex_none().text_sm().text_color(rgb(p.accent)).child(format!("Серия {number}")))
                            .when_some(label(&episode.name), |row, title|
                                row.child(div().min_w_0().truncate().text_sm().child(title.to_owned())));
                        grid = grid.child(if id > 0 {
                            let play = row.id(("title-episode", id as usize)).tab_stop(true).cursor_pointer().flex_1()
                                .hover(|row| row.bg(rgb(p.hover))).focus(|row| row.bg(rgb(p.hover)))
                                .on_click(cx.listener(move |s, _, w, cx| s.play_title(id, w, cx)))
                                .on_key_down(cx.listener(move |s, event: &gpui::KeyDownEvent, w, cx| {
                                    if !event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                        cx.stop_propagation();
                                        s.play_title(id, w, cx);
                                    }
                                }));
                            div().relative().w(px(preview_width)).flex_none().child(play)
                                .child(div().id(("title-download-episode", id as usize)).absolute().top_2().right_2()
                                    .tab_stop(true).cursor_pointer().bg(rgb(p.chrome))
                                    .px_2().py_2().rounded_md().hover(|button| button.bg(rgb(p.hover)))
                                    .tooltip(super::chrome::tooltip("Скачать серию", p))
                                    .child(icon("downloads", p.muted, 16.0))
                                    .on_click(cx.listener(move |s, _, w, cx| s.download_title(Some(id), w, cx))))
                                .into_any_element()
                        } else { row.into_any_element() });
                    }
                    episodes = episodes.child(grid);
                }
                if count > EPISODE_RENDER_LIMIT {
                    episodes = episodes.child(div().text_sm().text_color(rgb(p.muted))
                        .child(format!("Показано {EPISODE_RENDER_LIMIT} из {count}.")));
                }
            }
        }
        root.child(hero).child(episodes)
            .child(div().font_weight(FontWeight::SEMIBOLD).text_lg().child("Обсуждение тайтла"))
            .child(self.discussion_view(super::discussion::Subject::Title(base.id), cx)).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_episodes_without_renumbering_specials_or_reordering_feed() {
        let rows = [
            Episode { season: " 2 ".into(), number: "12.5".into(), ..Episode::default() },
            Episode { season: "1".into(), number: "2".into(), ..Episode::default() },
            Episode { season: "2".into(), number: "12".into(), ..Episode::default() },
            Episode { number: "OVA".into(), ..Episode::default() },
            Episode { season: "10".into(), number: "1".into(), ..Episode::default() },
        ];
        let sections = episode_sections(&rows);
        assert_eq!(sections.iter().map(|(name, _)| *name).collect::<Vec<_>>(), ["1", "2", "10", ""]);
        assert_eq!(sections[1].1.iter().map(|entry| entry.number.as_str()).collect::<Vec<_>>(), ["12.5", "12"]);
        assert_eq!(sections[3].1[0].number, "OVA");
        assert_eq!(label("  "), None);
    }

    #[test]
    fn bounds_the_amount_of_content_rendered_from_wire() {
        let rows = vec![Episode::default(); EPISODE_RENDER_LIMIT + 1];
        assert_eq!(episode_sections(&rows)[0].1.len(), EPISODE_RENDER_LIMIT);
    }
}
