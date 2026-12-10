//! Native library, watch activity and account bookmark views.

use std::sync::Arc;

use anilib_native::{
    api::models::{AnimeSummary, Bookmark, BookmarkFolder, Page},
    catalog,
    checkpoints::{Checkpoint, CheckpointStore},
    clips::{ClipRecord, ClipStore},
    error::{AppError, AppResult},
    library::{History, WatchEntry},
};
use gpui::{AnyElement, Context, Div, FontWeight, Stateful, div, prelude::*, px, rgb};

use super::{
    Content, Palette, Route, Section, WindowState, chrome::text_button, downloads_page::data_dir,
};

#[derive(Clone)]
pub(super) struct Records(Arc<Stores>);

struct Stores {
    history: History,
    checkpoints: CheckpointStore,
    clips: ClipStore,
    writes: parking_lot::Mutex<()>,
}

impl super::watch_page::Media {
    pub(super) async fn records(&self) -> AppResult<&Records> {
        self.records
            .get_or_try_init(|| async {
                let root = data_dir()
                    .ok_or_else(|| AppError::Io("Недоступна папка данных AniLib.".into()))?;
                tokio::task::spawn_blocking(move || {
                    Records(Arc::new(Stores {
                        history: History::load(&root.join("history.json")),
                        checkpoints: CheckpointStore::load(&root.join("checkpoints.json")),
                        clips: ClipStore::load(&root.join("clips.json")),
                        writes: parking_lot::Mutex::new(()),
                    }))
                })
                .await
                .map_err(|error| AppError::Other(error.to_string()))
            })
            .await
    }

    #[cfg(windows)]
    pub(super) fn save(&self, entry: WatchEntry, mark: bool, runtime: &tokio::runtime::Runtime) {
        let media = self.clone();
        runtime.spawn(async move {
            let Ok(records) = media.records().await else {
                return;
            };
            let records = records.clone();
            tokio::task::spawn_blocking(move || {
                if let Err(error) = records.update(entry, mark) {
                    log::warn!("Не удалось записать прогресс: {error}");
                }
            });
        });
    }
}

impl Records {
    pub(super) fn resume(&self, title: i64, episode: i64) -> Option<u32> {
        self.0
            .history
            .for_title(title)
            .into_iter()
            .find(|entry| entry.episode_id == episode && !entry.finished())
            .map(|entry| entry.position.max(0.0) as u32)
    }

    #[cfg(windows)]
    fn update(&self, mut entry: WatchEntry, mark: bool) -> AppResult<()> {
        let _lock = self.0.writes.lock();
        if mark {
            self.0.checkpoints.add(Checkpoint {
                id: String::new(),
                anime_id: entry.anime_id,
                slug_url: entry.slug_url.clone(),
                title: entry.title.clone(),
                episode_id: entry.episode_id,
                episode_number: entry.episode_number.clone(),
                time: entry.position,
                note: String::new(),
                created_at: entry.updated_at,
            })?;
        }
        let previous = self.0.history.for_title(entry.anime_id);
        if entry.cover.is_none() {
            entry.cover = previous
                .iter()
                .filter(|old| old.cover.is_some())
                .max_by_key(|old| old.updated_at)
                .and_then(|old| old.cover.clone());
        }
        let is_latest = previous
            .iter()
            .filter(|old| old.episode_id == entry.episode_id)
            .all(|old| old.updated_at <= entry.updated_at);
        if is_latest {
            self.0.history.save(entry)?;
        }
        Ok(())
    }
}

pub(super) enum Personal {
    Stats(Vec<WatchEntry>),
    Moments(Vec<Checkpoint>),
    Clips(Vec<ClipRecord>),
    Guest,
    Lists {
        folders: Vec<BookmarkFolder>,
        folder: Option<i64>,
        page: Page<Bookmark>,
    },
}

pub(super) fn time_label(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

fn list_row(
    id: impl Into<gpui::ElementId>,
    name: String,
    detail: String,
    p: Palette,
) -> Stateful<Div> {
    div()
        .id(id)
        .tab_stop(true)
        .min_w_0()
        .px_4()
        .py_3()
        .flex()
        .gap_4()
        .items_center()
        .rounded(px(10.0))
        .bg(rgb(p.panel))
        .border_1()
        .border_color(rgb(p.border))
        .hover(|row| row.bg(rgb(p.hover)))
        .focus(|row| row.border_color(rgb(p.accent)))
        .cursor_pointer()
        .child(
            div()
                .min_w_0()
                .flex_1()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(name),
        )
        .child(
            div()
                .flex_none()
                .text_sm()
                .text_color(rgb(p.muted))
                .child(detail),
        )
}

impl WindowState {
    pub(super) fn load_recent(&mut self, generation: u64, cx: &mut Context<Self>) {
        let media = self.media.clone();
        let task = self.runtime.spawn(async move {
            let records = media.records().await?.clone();
            tokio::task::spawn_blocking(move || records.0.history.recent_titles(18))
                .await
                .map_err(|error| AppError::Other(error.to_string()))
        });
        cx.spawn(async move |weak, cx| {
            let Ok(Ok(recent)) = task.await else {
                return;
            };
            let _ = weak.update(cx, |state, cx| {
                if state.generation != generation {
                    return;
                }
                state.recent = recent;
                state.load_recent_covers(generation, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn load_recent_covers(&mut self, generation: u64, cx: &mut Context<Self>) {
        use futures_util::{StreamExt, stream};
        let Some((client, cache)) = self.posters.fetcher() else {
            return;
        };
        let requests: Vec<_> = self
            .recent
            .iter()
            .filter(|entry| !entry.finished())
            .take(10)
            .map(|entry| (entry.anime_id, entry.slug_url.clone(), entry.cover.clone()))
            .collect();
        let api = self.api.clone();
        let task = self.runtime.spawn(async move {
            stream::iter(requests)
                .map(|(id, slug, url)| {
                    let (client, cache, api) = (&client, &cache, &api);
                    async move {
                        let mut image = None;
                        if let Some(url) = url {
                            image = super::posters::fetch_raster(client, cache, &url).await;
                        }
                        let image = match image {
                            Some(image) => image,
                            None => {
                                let slug = if slug.is_empty() {
                                    id.to_string()
                                } else {
                                    slug
                                };
                                let title = api.title(&slug).await.ok()?;
                                let url = super::posters::catalog_url(&title.base)?;
                                super::posters::fetch_raster(client, cache, url).await?
                            }
                        };
                        let poster = tokio::task::spawn_blocking(move || {
                            super::posters::render_image(image.resize_to_fill(
                                252,
                                378,
                                image::imageops::FilterType::Triangle,
                            ))
                        })
                        .await
                        .ok()?;
                        Some((id, poster))
                    }
                })
                .buffer_unordered(4)
                .filter_map(std::future::ready)
                .collect()
                .await
        });
        cx.spawn(async move |weak, cx| {
            let Ok(covers) = task.await else {
                return;
            };
            let _ = weak.update(cx, |s, cx| {
                if s.generation == generation {
                    s.recent_covers = covers;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn continue_watching(&self, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let items = self.recent.iter().filter(|entry| !entry.finished()).take(8);
        if items.clone().next().is_none() {
            return div();
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .my_4()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Продолжить просмотр"),
            )
            .child(
                div()
                    .flex()
                    .id("resume-strip")
                    .overflow_x_scroll()
                    .gap_4()
                    .pb_2()
                    .children(items.map(|entry| {
                        let route = watch_route(
                            entry.anime_id,
                            &entry.slug_url,
                            &entry.title,
                            entry.episode_id,
                            None,
                        );
                        let fraction = if entry.duration > 0.0 {
                            (entry.position / entry.duration).clamp(0.0, 1.0) as f32
                        } else {
                            0.0
                        };
                        let cover = self
                            .recent_covers
                            .get(&entry.anime_id)
                            .or_else(|| {
                                let Content::Feed(feed) = &self.content else {
                                    return None;
                                };
                                let item =
                                    feed.items.iter().find(|item| item.id == entry.anime_id)?;
                                let url = super::posters::catalog_url(item)?;
                                self.posters.images.get(url)
                            })
                            .cloned();
                        div()
                            .id(("resume", entry.episode_id as usize))
                            .w(px(175.0))
                            .flex_none()
                            .tab_stop(true)
                            .flex()
                            .flex_col()
                            .gap_2()
                            .cursor_pointer()
                            .hover(|card| card.text_color(rgb(p.accent)))
                            .active(|card| card.opacity(0.8))
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h(px(248.0))
                                    .rounded(px(12.0))
                                    .overflow_hidden()
                                    .bg(rgb(p.panel))
                                    .when_some(cover, |poster, cover| {
                                        poster.child(
                                            gpui::img(cover)
                                                .size_full()
                                                .rounded(px(12.0))
                                                .object_fit(gpui::ObjectFit::Fill),
                                        )
                                    })
                                    .child(
                                        div()
                                            .absolute()
                                            .left_2()
                                            .right_2()
                                            .bottom_2()
                                            .h(px(4.0))
                                            .rounded_full()
                                            .bg(gpui::rgba(0x00000088))
                                            .child(
                                                div()
                                                    .h_full()
                                                    .w(gpui::relative(fraction))
                                                    .bg(rgb(p.accent))
                                                    .rounded_full(),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .line_clamp(2)
                                    .child(entry.title.clone()),
                            )
                            .child(div().text_sm().text_color(rgb(p.muted)).child(format!(
                                "Серия {} · {}",
                                entry.episode_number,
                                time_label(entry.position)
                            )))
                            .on_click(cx.listener(move |state, _, window, cx| {
                                state.navigate(route.clone(), window, cx)
                            }))
                    })),
            )
    }

    pub(super) fn load_personal(
        &mut self,
        section: Section,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        if section == Section::Lists {
            self.load_lists(None, 1, cx);
            return;
        }
        self.content = Content::Loading;
        cx.notify();
        let media = self.media.clone();
        let task = self.runtime.spawn(async move {
            let records = media.records().await?.clone();
            tokio::task::spawn_blocking(move || match section {
                Section::Moments => Personal::Moments(records.0.checkpoints.list(None)),
                Section::Clips => Personal::Clips(records.0.clips.list(None)),
                _ => Personal::Stats(records.0.history.all()),
            })
            .await
            .map_err(|error| AppError::Other(error.to_string()))
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |s, cx| {
                if s.generation != generation {
                    return;
                }
                s.content = match result {
                    Ok(Ok(personal)) => Content::Personal(personal),
                    _ => Content::Error("Не удалось прочитать данные просмотра."),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn load_lists(&mut self, folder: Option<i64>, page: u32, cx: &mut Context<Self>) {
        let Some(api) = self.account.read(cx).api().cloned() else {
            self.content = Content::Personal(Personal::Guest);
            cx.notify();
            return;
        };
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.content = Content::Loading;
        cx.notify();
        let task = self.runtime.spawn(async move {
            let folders = api.folders().await?;
            let folder = folder
                .filter(|id| folders.iter().any(|folder| folder.id == *id))
                .or_else(|| folders.first().map(|folder| folder.id));
            let page = match folder {
                Some(folder) => {
                    api.bookmarks(folder, page, Some("updated_at".into()), None)
                        .await?
                }
                None => Page {
                    items: vec![],
                    page: 1,
                    has_next: false,
                    seed: None,
                },
            };
            Ok::<_, AppError>(Personal::Lists {
                folders,
                folder,
                page,
            })
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |s, cx| {
                if s.generation != generation {
                    return;
                }
                s.content = match result {
                    Ok(Ok(lists)) => Content::Personal(lists),
                    Ok(Err(AppError::Auth(_))) => Content::Personal(Personal::Guest),
                    _ => Content::Error("Не удалось загрузить списки."),
                };
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn personal_page(&self, section: Section, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let root = div().flex().flex_col().gap_3().child(
            div()
                .text_size(px(26.0))
                .font_weight(FontWeight::BOLD)
                .child(section.label()),
        );
        let Content::Personal(data) = &self.content else {
            return root.child(self.message_for_content(cx)).into_any_element();
        };
        let note = |text: &'static str| {
            div()
                .p_4()
                .rounded(px(10.0))
                .bg(rgb(p.panel))
                .text_color(rgb(p.muted))
                .child(text)
        };
        match data {
            Personal::Guest => root
                .child(note("Войдите в аккаунт AniLib, чтобы открыть списки."))
                .child(
                    div()
                        .flex()
                        .child(
                            text_button("lists-account", "Войти", p).on_click(cx.listener(
                                |s, _, w, cx| s.navigate(Route::section(Section::Account), w, cx),
                            )),
                        ),
                ),
            Personal::Lists {
                folders,
                folder,
                page,
            } => {
                let previous = page.page.saturating_sub(1);
                let next = page.page.saturating_add(1);
                let selected = *folder;
                root.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .children(folders.iter().map(|item| {
                            let id = item.id;
                            div()
                                .id(("list-folder", id as usize))
                                .tab_stop(true)
                                .px_3()
                                .py_2()
                                .rounded_md()
                                .bg(rgb(p.control))
                                .when(Some(id) == *folder, |chip| chip.text_color(rgb(p.accent)))
                                .hover(|chip| chip.bg(rgb(p.hover)))
                                .cursor_pointer()
                                .child(format!("{} · {}", item.name, item.count))
                                .on_click(
                                    cx.listener(move |s, _, _, cx| s.load_lists(Some(id), 1, cx)),
                                )
                        })),
                )
                .when(page.items.is_empty(), |root| {
                    root.child(note("В этом списке пока нет тайтлов."))
                })
                .children(page.items.iter().map(|item| {
                    let mut title = item.media.clone();
                    if title.id == 0 {
                        title.id = item.media_id;
                    }
                    list_row(
                        ("bookmark", item.id as usize),
                        catalog::localized(&title).into(),
                        "Открыть тайтл".into(),
                        p,
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.navigate(Route::Details(Box::new(title.clone())), w, cx)
                    }))
                }))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .when(previous > 0, |row| {
                            row.child(text_button("lists-prev", "Назад", p).on_click(
                                cx.listener(move |s, _, _, cx| {
                                    s.load_lists(selected, previous, cx)
                                }),
                            ))
                        })
                        .when(page.has_next, |row| {
                            row.child(text_button("lists-next", "Далее", p).on_click(
                                cx.listener(move |s, _, _, cx| s.load_lists(selected, next, cx)),
                            ))
                        }),
                )
            }
            Personal::Stats(entries) => {
                let titles = entries
                    .iter()
                    .map(|entry| entry.anime_id)
                    .collect::<std::collections::HashSet<_>>()
                    .len();
                let watched = entries.iter().filter(|entry| entry.finished()).count();
                let duration = entries.iter().map(|entry| entry.position).sum::<f64>();
                root.child(
                    div().flex().gap_3().children(
                        [
                            format!("Тайтлы · {titles}"),
                            format!("Просмотрено серий · {watched}"),
                            format!("Время просмотра · {}", time_label(duration)),
                        ]
                        .map(|text| {
                            div()
                                .flex_1()
                                .rounded_md()
                                .bg(rgb(p.panel))
                                .p_4()
                                .child(text)
                        }),
                    ),
                )
                .when(entries.is_empty(), |root| {
                    root.child(note("История появится после просмотра серий."))
                })
                .children(entries.iter().take(100).map(|entry| {
                    let route = watch_route(
                        entry.anime_id,
                        &entry.slug_url,
                        &entry.title,
                        entry.episode_id,
                        None,
                    );
                    list_row(
                        ("history-episode", entry.episode_id as usize),
                        entry.title.clone(),
                        format!(
                            "Серия {} · {}",
                            entry.episode_number,
                            time_label(entry.position)
                        ),
                        p,
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.navigate(route.clone(), w, cx)))
                }))
            }
            Personal::Moments(items) => root
                .when(items.is_empty(), |root| {
                    root.child(note("Сохраняйте моменты кнопкой «Момент» в плеере."))
                })
                .children(items.iter().map(|item| {
                    let route = watch_route(
                        item.anime_id,
                        &item.slug_url,
                        &item.title,
                        item.episode_id,
                        Some(item.time as u32),
                    );
                    list_row(
                        gpui::SharedString::from(item.id.clone()),
                        item.title.clone(),
                        format!("Серия {} · {}", item.episode_number, time_label(item.time)),
                        p,
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.navigate(route.clone(), w, cx)))
                })),
            Personal::Clips(items) => root
                .when(items.is_empty(), |root| {
                    root.child(note("Сохранённых клипов пока нет."))
                })
                .children(items.iter().map(|item| {
                    let path = std::path::PathBuf::from(&item.path);
                    list_row(
                        gpui::SharedString::from(item.id.clone()),
                        item.meta.title.clone(),
                        format!(
                            "Серия {} · {}–{}",
                            item.meta.episode_number,
                            time_label(item.meta.start),
                            time_label(item.meta.end)
                        ),
                        p,
                    )
                    .on_click(move |_, _, cx| {
                        if let Ok(url) = url::Url::from_file_path(&path) {
                            cx.open_url(url.as_str());
                        }
                    })
                })),
        }
        .into_any_element()
    }
}

fn watch_route(
    anime_id: i64,
    slug: &str,
    title: &str,
    episode_id: i64,
    start: Option<u32>,
) -> Route {
    Route::Watch {
        title: Box::new(AnimeSummary {
            id: anime_id,
            slug_url: slug.into(),
            rus_name: Some(title.into()),
            ..Default::default()
        }),
        episode_id,
        start,
    }
}
