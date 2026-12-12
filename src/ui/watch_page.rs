//! GPUI watch route and the Windows video surface.

use std::sync::Arc;

use anilib_native::{
    api::{
        AnimeApi,
        models::{AnimeSummary, Episode, Player, VideoQuality},
        resolve_video_url,
    },
    catalog,
    error::{AppError, AppResult},
    events::NullSink,
    media::{MediaManager, MediaTuning, downloads::DownloadRequest, server},
};
use futures_util::{StreamExt, stream};
use gpui::{AnyElement, Context, Window, div, prelude::*, px, rgb};

use super::{
    Content, Route, WindowState,
    chrome::{icon, text_button},
    downloads_page::data_dir,
};

#[derive(Clone)]
pub(super) struct Media {
    manager: Option<Arc<MediaManager>>,
    started: Arc<tokio::sync::OnceCell<()>>,
    pub(super) records: Arc<tokio::sync::OnceCell<super::personal::Records>>,
    #[cfg(all(test, windows))]
    quality_fixture: Option<Arc<quality_fixture::Sources>>,
}

impl Media {
    pub(super) fn new(prefs: super::prefs::PlaybackPreferences) -> Self {
        Self {
            manager: data_dir().map(|root| {
                MediaManager::new(
                    root.join("video-cache"),
                    root.join("Downloads"),
                    &root.join("downloads.json"),
                    MediaTuning {
                        connections: usize::from(prefs.stream_connections),
                        cache_limit: u64::from(prefs.video_cache_gb) * 1024 * 1024 * 1024,
                        ..MediaTuning::default()
                    },
                    Arc::new(NullSink),
                )
            }),
            started: Arc::new(tokio::sync::OnceCell::new()),
            records: Arc::new(tokio::sync::OnceCell::new()),
            #[cfg(all(test, windows))]
            quality_fixture: None,
        }
    }

    pub(super) fn apply_preferences(&self, prefs: super::prefs::PlaybackPreferences) {
        if let Some(manager) = &self.manager {
            let mut tuning = manager.tuning();
            tuning.connections = usize::from(prefs.stream_connections);
            tuning.cache_limit = u64::from(prefs.video_cache_gb) * 1024 * 1024 * 1024;
            manager.set_tuning(tuning);
        }
    }

    pub(super) fn thumbnail_store(&self) -> Option<&Arc<MediaManager>> {
        self.manager.as_ref()
    }

    pub(super) async fn manager(&self) -> AppResult<&Arc<MediaManager>> {
        let manager = self
            .manager
            .as_ref()
            .ok_or_else(|| AppError::Other("Недоступна папка данных AniLib.".into()))?;
        self.started
            .get_or_try_init(|| async {
                server::start(manager.clone()).await?;
                MediaManager::resume_downloads(manager);
                Ok::<_, AppError>(())
            })
            .await?;
        Ok(manager)
    }
}

#[derive(Clone)]
struct Source {
    player_id: i64,
    team: String,
    domain: Option<String>,
    quality: VideoQuality,
}

pub(super) struct WatchPage {
    pub(super) title: AnimeSummary,
    episode: Episode,
    episodes: Vec<Episode>,
    sources: Vec<Source>,
    #[cfg_attr(not(windows), allow(dead_code))]
    start: Option<u32>,
    selected: usize,
    revision: usize,
    stream: Option<String>,
    error: Option<&'static str>,
    guest: bool,
    show_teams: bool,
    #[cfg(windows)]
    menu: Option<surface::PlayerMenu>,
    #[cfg(windows)]
    menu_sequence: usize,
    #[cfg(windows)]
    glass: Option<Arc<gpui::RenderImage>>,
    #[cfg(windows)]
    presentation: Option<surface::SourcePresentation>,
    pub(super) theater: bool,
    status: Option<&'static str>,
}

fn direct_sources(mut players: Vec<Player>, preferred_quality: i64) -> Vec<Source> {
    players.sort_by_key(|player| std::cmp::Reverse(player.views));
    players
        .into_iter()
        .filter(|player| player.player.eq_ignore_ascii_case("animelib"))
        .filter_map(|player| {
            let mut qualities = player.video?.quality;
            qualities.retain(|variant| variant.quality > 0 && !variant.href.is_empty());
            qualities.sort_by_key(|variant| {
                (
                    variant.quality > preferred_quality,
                    variant.quality.abs_diff(preferred_quality),
                )
            });
            let team = player
                .team
                .map(|team| team.name)
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "AniLib".into());
            Some(qualities.into_iter().map(move |quality| Source {
                player_id: player.id,
                team: team.clone(),
                domain: player.video_domain.clone(),
                quality,
            }))
        })
        .flatten()
        .collect()
}

async fn remote_source(api: &AnimeApi, source: &Source) -> AppResult<String> {
    let servers = if source.quality.href.starts_with("https://") {
        Vec::new()
    } else {
        api.constants().await?.video_servers
    };
    let remote = resolve_video_url(&servers, source.domain.as_deref(), &source.quality.href)?;
    let url = url::Url::parse(&remote).map_err(|error| AppError::Other(error.to_string()))?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || !url.domain().is_some_and(|host| {
            ["cdnlibs.org", "imglib.info"].iter().any(|suffix| {
                host == *suffix
                    || host
                        .strip_suffix(suffix)
                        .is_some_and(|prefix| prefix.ends_with('.'))
            })
        })
    {
        return Err(AppError::Other("Недопустимый адрес видео.".into()));
    }
    Ok(remote)
}

async fn open_source(api: &AnimeApi, media: &Media, source: Source) -> AppResult<String> {
    #[cfg(all(test, windows))]
    if let Some(fixture) = &media.quality_fixture {
        return fixture.resolve(&source);
    }
    let remote = remote_source(api, &source).await?;
    let manager = media.manager().await?;
    manager
        .open_stream(&remote, false)
        .await
        .map(|info| info.stream_url)
}

impl Media {
    #[cfg(windows)]
    pub(super) async fn thumbnail_url(&self, api: &AnimeApi, episode_id: i64) -> AppResult<String> {
        let players = api.episode(episode_id).await?.players.unwrap_or_default();
        let source = direct_sources(players, 360)
            .into_iter()
            .next()
            .ok_or_else(|| AppError::Other("Нет прямого источника.".into()))?;
        let remote = remote_source(api, &source).await?;
        Ok(self
            .manager()
            .await?
            .open_stream(&remote, true)
            .await?
            .stream_url)
    }

    pub(super) async fn queue_downloads(
        &self,
        api: &AnimeApi,
        title: &AnimeSummary,
        episodes: Vec<Episode>,
        preferred_quality: i64,
    ) -> AppResult<usize> {
        let manager = self.manager().await?;
        let mut jobs = stream::iter(episodes)
            .map(|episode| async move {
                let players = api.episode(episode.id).await?.players.unwrap_or_default();
                let source = direct_sources(players, preferred_quality)
                    .into_iter()
                    .next()
                    .ok_or_else(|| AppError::Other("Нет прямого источника.".into()))?;
                let request = DownloadRequest {
                    url: remote_source(api, &source).await?,
                    anime_id: title.id,
                    slug_url: title.slug_url.clone(),
                    title: catalog::localized(title).into(),
                    cover: super::posters::title_url(title).map(str::to_owned),
                    episode_id: episode.id,
                    episode_number: episode.number,
                    team: source.team,
                    quality: source.quality.quality,
                };
                MediaManager::start_download(manager, request).map(|_| ())
            })
            .buffer_unordered(2);
        let mut queued = 0;
        let mut first_error = None;
        while let Some(result) = jobs.next().await {
            match result {
                Ok(()) => queued += 1,
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }
        if queued == 0
            && let Some(error) = first_error
        {
            return Err(error);
        }
        Ok(queued)
    }
}

impl WatchPage {
    pub(super) fn episode_ids(&self) -> Vec<i64> {
        self.episodes.iter().map(|episode| episode.id).collect()
    }
    pub(super) fn selected_quality(&self) -> Option<i64> {
        self.sources.get(self.selected).map(|s| s.quality.quality)
    }

    pub(super) async fn offline(
        media: &Media,
        id: &str,
        request: DownloadRequest,
    ) -> AppResult<Self> {
        let manager = media.manager().await?;
        let path = manager
            .download_file(id)
            .ok_or_else(|| AppError::Other("Скачанный файл удалён или перемещён.".into()))?;
        if !tokio::fs::try_exists(&path).await? {
            return Err(AppError::Other(
                "Скачанный файл удалён или перемещён.".into(),
            ));
        }
        let stream = manager
            .register_file(id, path)
            .ok_or_else(|| AppError::Other("Не удалось открыть скачанную серию.".into()))?;
        let start = media
            .records()
            .await
            .ok()
            .and_then(|records| records.resume(request.anime_id, request.episode_id));
        let title = AnimeSummary {
            id: request.anime_id,
            slug_url: request.slug_url,
            rus_name: Some(request.title),
            ..Default::default()
        };
        let episode = Episode {
            id: request.episode_id,
            anime_id: request.anime_id,
            number: request.episode_number,
            ..Default::default()
        };
        Ok(Self {
            title,
            episode,
            episodes: vec![],
            sources: vec![],
            start,
            selected: 0,
            revision: 0,
            stream: Some(stream),
            error: None,
            guest: false,
            show_teams: false,
            #[cfg(windows)]
            menu: None,
            #[cfg(windows)]
            menu_sequence: 0,
            #[cfg(windows)]
            glass: None,
            #[cfg(windows)]
            presentation: None,
            theater: false,
            status: None,
        })
    }

    pub(super) async fn load(
        api: &AnimeApi,
        authenticated: Option<&AnimeApi>,
        media: &Media,
        title: AnimeSummary,
        episode_id: i64,
        start: Option<u32>,
        preferred_quality: i64,
    ) -> AppResult<Self> {
        let playback = authenticated.unwrap_or(api);
        let guest = authenticated.is_none();
        let (episode, episodes) =
            tokio::join!(playback.episode(episode_id), api.episodes(title.id));
        let mut episode = episode?;
        let sources = direct_sources(
            episode.players.take().unwrap_or_default(),
            preferred_quality,
        );
        let error = match (sources.is_empty(), guest) {
            (false, _) => None,
            (true, true) => Some("Войдите в AnimeLib, чтобы получить прямые источники видео."),
            (true, false) => Some("У этой серии нет прямого видео AniLib."),
        };
        let start = match start {
            Some(start) => Some(start),
            None => media
                .records()
                .await
                .ok()
                .and_then(|records| records.resume(title.id, episode_id)),
        };
        let mut episodes = episodes.unwrap_or_default();
        super::title_page::sort_episodes(&mut episodes);
        Ok(Self {
            title,
            episode,
            episodes,
            sources,
            start,
            selected: 0,
            revision: 0,
            stream: None,
            error,
            guest,
            show_teams: false,
            #[cfg(windows)]
            menu: None,
            #[cfg(windows)]
            menu_sequence: 0,
            #[cfg(windows)]
            glass: None,
            #[cfg(windows)]
            presentation: None,
            theater: false,
            status: None,
        })
    }
}

impl WindowState {
    #[cfg(windows)]
    pub(super) fn capture_watch_frame(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let Content::Watch(page) = &mut self.content else {
            return;
        };
        let (Some(url), Some(path)) = (page.stream.clone(), data_dir()) else {
            return;
        };
        page.status = Some("Сохраняем кадр…");
        let generation = self.generation;
        let episode_id = page.episode.id;
        let file = path.join("Screenshots").join(format!(
            "{episode_id}-{}.png",
            anilib_native::auth::now_ms()
        ));
        let task = self.runtime.spawn_blocking(move || -> Option<()> {
            let frame = super::episode_thumbs::decode::screenshot(&url, seconds).ok()?;
            std::fs::create_dir_all(file.parent()?).ok()?;
            frame.save(&file).ok()
        });
        cx.spawn(async move |weak, cx| {
            let saved = matches!(task.await, Ok(Some(())));
            let _ = weak.update(cx, |s, cx| {
                if s.generation == generation
                    && let Content::Watch(page) = &mut s.content
                {
                    page.status = Some(if saved {
                        "Кадр сохранён в папку Screenshots"
                    } else {
                        "Не удалось сохранить кадр"
                    });
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    #[cfg(windows)]
    pub(super) fn download_watch_source(&mut self, cx: &mut Context<Self>) {
        let Content::Watch(page) = &mut self.content else {
            return;
        };
        let Some(source) = page.sources.get(page.selected).cloned() else {
            return;
        };
        let (api, media) = (self.api.clone(), self.media.clone());
        let (title, episode) = (page.title.clone(), page.episode.clone());
        let generation = self.generation;
        page.status = Some("Подготавливаем загрузку…");
        let task = self.runtime.spawn(async move {
            let url = remote_source(&api, &source).await?;
            let request = DownloadRequest {
                url,
                anime_id: title.id,
                slug_url: title.slug_url.clone(),
                title: catalog::localized(&title).into(),
                cover: super::posters::title_url(&title).map(str::to_owned),
                episode_id: episode.id,
                episode_number: episode.number,
                team: source.team,
                quality: source.quality.quality,
            };
            MediaManager::start_download(media.manager().await?, request)
        });
        cx.spawn(async move |weak, cx| {
            let queued = matches!(task.await, Ok(Ok(_)));
            let _ = weak.update(cx, |s, cx| {
                if s.generation == generation
                    && let Content::Watch(page) = &mut s.content
                {
                    page.status = Some(if queued {
                        "Серия добавлена в загрузки"
                    } else {
                        "Не удалось начать загрузку"
                    });
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn choose_source(&mut self, index: usize, cx: &mut Context<Self>) {
        #[cfg(windows)]
        let presentation = self.video_presentation();
        let Content::Watch(page) = &mut self.content else {
            return;
        };
        let Some(source) = page.sources.get(index).cloned() else {
            return;
        };
        if page.selected == index && page.revision != 0 && page.error.is_none() {
            return;
        }
        #[cfg(windows)]
        {
            self.movie = None;
            if let Some(presentation) = presentation {
                page.presentation = Some(presentation);
            }
        }
        page.selected = index;
        page.revision = page.revision.wrapping_add(1);
        let revision = page.revision;
        page.stream = None;
        page.error = None;
        let generation = self.generation;
        let api = self.api.clone();
        let media = self.media.clone();
        let task = self
            .runtime
            .spawn(async move { open_source(&api, &media, source).await });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |state, cx| {
                if state.generation != generation {
                    return;
                }
                let Content::Watch(page) = &mut state.content else {
                    return;
                };
                if page.revision != revision {
                    return;
                }
                match result {
                    Ok(Ok(url)) => page.stream = Some(url),
                    _ => page.error = Some("Не удалось открыть видео. Выберите другой источник."),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn watch_page(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let back = text_button("watch-back", "Назад", p)
            .child(icon("back", p.muted, 16.0))
            .on_click(cx.listener(|s, _, w, cx| s.history_go(false, w, cx)));
        let root = div().flex().flex_col().gap_3();
        let Content::Watch(page) = &self.content else {
            return root
                .child(div().flex().child(back))
                .child(self.message_for_content(cx))
                .into_any_element();
        };
        let fullscreen = window.is_fullscreen();
        let viewport: f32 = window.viewport_size().width.into();
        let has_sidebar = !page.episodes.is_empty() || !page.sources.is_empty();
        let side_below = viewport < 1100.0 || page.theater || !has_sidebar;
        let available = (viewport - if side_below { 92.0 } else { 438.0 }).max(260.0);
        let height = if fullscreen {
            f32::from(window.viewport_size().height).max(120.0)
        } else {
            (available * 9.0 / 16.0)
                .min((f32::from(window.viewport_size().height) - 112.0).max(240.0))
        };
        let player = div()
            .relative()
            .w_full()
            .h(px(height))
            .rounded(px(12.0))
            .bg(rgb(0x08080b))
            .flex()
            .items_center()
            .justify_center();
        #[cfg(windows)]
        let overlay = surface::OverlayGeometry::default();
        #[cfg(windows)]
        let player =
            match (&page.stream, page.error) {
                (Some(_), None) => player.child(self.video_surface(&overlay, cx)),
                (_, error) => player.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_2()
                        .child(error.unwrap_or("Открываем видео…"))
                        .when(page.guest && page.sources.is_empty(), |info| {
                            info.child(text_button("watch-signin", "Войти", p).on_click(
                                cx.listener(|s, _, w, cx| {
                                    s.navigate(Route::section(super::Section::Account), w, cx)
                                }),
                            ))
                        }),
                ),
            }
            .child(self.player_overlay(page, p, fullscreen, available, &overlay, window, cx));
        #[cfg(not(windows))]
        let player = player.child(
            page.error
                .unwrap_or("Встроенное воспроизведение доступно на Windows."),
        );
        let selected = page.sources.get(page.selected);
        let same_team = |left: &Source, right: &Source| {
            left.player_id == right.player_id && left.team == right.team
        };
        let team_count = page
            .sources
            .iter()
            .enumerate()
            .filter(|(i, source)| *i == 0 || !same_team(&page.sources[i - 1], source))
            .count();
        let sources = page
            .sources
            .iter()
            .enumerate()
            .filter(|(i, source)| *i == 0 || !same_team(&page.sources[i - 1], source))
            .map(|(index, source)| {
                div()
                    .id(("watch-source", index))
                    .tab_stop(true)
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .hover(|s| s.bg(rgb(p.hover)))
                    .when(
                        selected.is_some_and(|selected| same_team(source, selected)),
                        |s| s.bg(rgb(p.control)).text_color(rgb(p.accent)),
                    )
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon("mic", p.muted, 15.0))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .child(source.team.clone()),
                    )
                    .child(
                        div()
                            .px_1()
                            .rounded_md()
                            .bg(rgb(p.control))
                            .text_xs()
                            .child(format!("{}p", source.quality.quality)),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| s.choose_source(index, cx)))
            });
        let episodes = page
            .episodes
            .iter()
            .filter(|episode| episode.id > 0)
            .map(|episode| {
                let id = episode.id;
                div()
                    .id(("watch-episode", id as usize))
                    .tab_stop(true)
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .hover(|s| s.bg(rgb(p.hover)))
                    .when(id == page.episode.id, |s| {
                        s.bg(rgb(p.control)).text_color(rgb(p.accent))
                    })
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(self.episode_preview(episode.id, &episode.number, 92.0, p))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(format!("Серия {}", episode.number))
                            .when(!episode.name.is_empty(), |b| {
                                b.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(p.muted))
                                        .child(episode.name.clone()),
                                )
                            }),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        let Content::Watch(page) = &s.content else {
                            return;
                        };
                        s.navigate(
                            Route::Watch {
                                title: Box::new(page.title.clone()),
                                episode_id: id,
                                start: None,
                            },
                            w,
                            cx,
                        );
                    }))
            });
        let sidebar = div()
            .id("watch-sidebar")
            .h(px(if side_below {
                height.min(460.0)
            } else {
                height + 60.0
            }))
            .when(side_below, |side| side.w_full())
            .when(!side_below, |side| side.w(px(330.0)))
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .min_h_0()
            .rounded(px(14.0))
            .bg(rgb(p.panel))
            .child(
                div()
                    .flex()
                    .gap_1()
                    .bg(rgb(p.chrome))
                    .p_1()
                    .rounded_md()
                    .children(
                        [
                            (false, format!("Серии · {}", page.episodes.len())),
                            (true, format!("Озвучка · {team_count}")),
                        ]
                        .map(|(teams, label)| {
                            div()
                                .id(if teams {
                                    "watch-team-tab"
                                } else {
                                    "watch-episode-tab"
                                })
                                .tab_stop(true)
                                .flex_1()
                                .py_1()
                                .rounded_md()
                                .text_center()
                                .cursor_pointer()
                                .when(page.show_teams == teams, |tab| tab.bg(rgb(p.control)))
                                .hover(|tab| tab.bg(rgb(p.hover)))
                                .child(label)
                                .on_click(cx.listener(move |state, _, _, cx| {
                                    if let Content::Watch(page) = &mut state.content {
                                        page.show_teams = teams;
                                        cx.notify();
                                    }
                                }))
                        }),
                    ),
            )
            .child(
                div()
                    .id("watch-side-scroll")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .when(page.show_teams, |side| {
                        side.children(sources)
                            .when(team_count == 0, |side| side.child("Нет прямых источников"))
                    })
                    .when(!page.show_teams, |side| side.children(episodes)),
            );
        let player = div().flex().flex_col().flex_1().min_w_0().child(player);
        if fullscreen {
            return player.into_any_element();
        }
        use super::discussion::Subject;
        let subject = if self.discussion.on_title {
            Subject::Title(page.title.id)
        } else {
            Subject::Episode(page.episode.id)
        };
        let main = div()
            .flex()
            .flex_col()
            .gap_3()
            .flex_1()
            .min_w_0()
            .child(player)
            .child(
                div().flex().items_center().gap_3().child(back).child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(catalog::localized(&page.title).to_owned()),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(p.muted))
                                .child(match selected {
                                    Some(source) => format!(
                                        "Серия {} · {} · {}p",
                                        page.episode.number, source.team, source.quality.quality
                                    ),
                                    None => format!("Серия {}", page.episode.number),
                                }),
                        ),
                ),
            )
            .when_some(page.status, |main, status| {
                main.child(div().text_sm().text_color(rgb(p.muted)).child(status))
            })
            .child(div().flex().gap_1().children(
                [(false, "Комментарии к серии"), (true, "Обсуждение тайтла")].map(
                    |(title, label)| {
                        text_button(
                            if title {
                                "watch-discussion-title"
                            } else {
                                "watch-discussion-episode"
                            },
                            label,
                            p,
                        )
                        .when(self.discussion.on_title == title, |b| {
                            b.text_color(rgb(p.accent))
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.discussion.on_title = title;
                            cx.notify();
                        }))
                    },
                ),
            ))
            .child(self.discussion_view(subject, cx));
        root.child(
            div()
                .flex()
                .gap_4()
                .when(side_below, |row| row.flex_col())
                .child(main)
                .when(
                    !page.episodes.is_empty() || !page.sources.is_empty(),
                    |row| row.child(sidebar),
                ),
        )
        .into_any_element()
    }
}

#[cfg(all(test, windows))]
mod quality_fixture;
#[cfg(windows)]
mod resume_position;
#[cfg(windows)]
mod surface;
#[cfg(windows)]
pub(super) use surface::Movie;

#[cfg(test)]
mod tests {
    use super::*;
    use anilib_native::api::models::{TeamRef, VideoInfo};

    #[test]
    fn source_options_keep_all_direct_qualities_and_prefer_requested_height() {
        let make = |player: &str, team: &str, views, qualities: &[i64]| Player {
            player: player.into(),
            views,
            team: Some(TeamRef {
                name: team.into(),
                ..Default::default()
            }),
            video: Some(VideoInfo {
                quality: qualities
                    .iter()
                    .map(|&quality| VideoQuality {
                        quality,
                        href: format!("video-{quality}.mp4"),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let sources = direct_sources(
            vec![
                make("Kodik", "Плеер с сайта", 60, &[720]),
                make("Animelib", "Озвучка 2", 12, &[720]),
                make("Animelib", "Озвучка 1", 31, &[1080, 480, 720, 0]),
            ],
            720,
        );
        let labels = sources
            .iter()
            .map(|source| (source.team.as_str(), source.quality.quality))
            .collect::<Vec<_>>();
        assert_eq!(
            labels,
            [
                ("Озвучка 1", 720),
                ("Озвучка 1", 480),
                ("Озвучка 1", 1080),
                ("Озвучка 2", 720)
            ]
        );
    }
}
