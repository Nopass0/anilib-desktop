use std::{borrow::Cow, path::PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use anilib_native::{
    api::{
        AnimeApi,
        models::{AnimeSummary, Page},
    },
    catalog::{self, Feed, Title},
    error::{AppError, AppResult},
    net::ApiConfig,
};
use gpui::{
    App, AppContext as _, Application, AssetSource, Bounds, Context, Div, FocusHandle, KeyDownEvent, Stateful,
    Window, WindowBounds, WindowOptions, div, img, prelude::*, px, rgb, size,
};

const LOGO_PATH: &str = "anilib.svg";
const LOGO: &[u8] = include_bytes!("../assets/anilib.svg");

/// Native UI assets embedded into the executable.
struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok((path == LOGO_PATH).then_some(Cow::Borrowed(LOGO)))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<gpui::SharedString>> {
        Ok(if path.is_empty() { vec![LOGO_PATH.into()] } else { vec![] })
    }
}

const BACKGROUND: u32 = 0x10111a;
const PANEL: u32 = 0x191b2a;
const MUTED: u32 = 0xa6aac0;
const TEXT: u32 = 0xe9ebf8;
const ACCENT: u32 = 0xada1ff;

enum Content {
    Loading,
    Feed(Page<AnimeSummary>),
    Title(Box<Title>),
    Error(&'static str),
}

struct WindowState {
    runtime: Arc<tokio::runtime::Runtime>,
    api: AnimeApi,
    focus: FocusHandle,
    search: String,
    feed: Feed,
    page: u32,
    generation: u64,
    latest: Arc<AtomicU64>,
    slots: Arc<tokio::sync::Semaphore>,
    content: Content,
}

/// Locate a cache reserved for the native client's public responses, never the old session.
fn public_cache_dir() -> Option<PathBuf> {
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

/// Open the native view and use a dedicated runtime for network and cache work.
fn main() {
    let setup = (|| -> Result<_, Box<dyn std::error::Error>> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let api = catalog::anonymous_with_cache(ApiConfig::default(), public_cache_dir())?;
        Ok((Arc::new(runtime), api))
    })();
    match setup {
        Ok((runtime, api)) => Application::new().with_assets(Assets).run(move |cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(1060.), px(710.)), cx);
            if let Err(error) = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(700.), px(490.))),
                    ..Default::default()
                },
                move |window, cx| {
                    window.set_window_title("AniLib · Native Preview");
                    let handle = cx.new(|cx| {
                        let focus = cx.focus_handle();
                        window.focus(&focus);
                        let mut state = WindowState {
                            runtime,
                            api,
                            focus,
                            search: String::new(),
                            feed: Feed::Latest,
                            page: 1,
                            generation: 0,
                            latest: Arc::new(AtomicU64::new(0)),
                            slots: Arc::new(tokio::sync::Semaphore::new(2)),
                            content: Content::Loading,
                        };
                        state.load_feed(cx);
                        state
                    });
                    handle
                },
            ) {
                eprintln!("Could not open AniLib: {error}");
                cx.quit();
            } else {
                cx.activate(true);
            }
        }),
        Err(error) => eprintln!("Could not initialize AniLib: {error}"),
    }
}

impl WindowState {
    /// Start an operation and update only if this is still the latest navigation request.
    fn request(
        &mut self,
        job: impl Future<Output = AppResult<Content>> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.latest.store(generation, Ordering::Relaxed);
        self.content = Content::Loading;
        let (slots, latest) = (self.slots.clone(), self.latest.clone());
        let task = self.runtime.spawn(async move {
            let _permit = slots.acquire().await.map_err(|_| AppError::Cancelled)?;
            if latest.load(Ordering::Relaxed) != generation {
                return Err(AppError::Cancelled);
            }
            // Let existing requests settle so the engine always cleans up an in-flight cache entry.
            job.await
        });
        cx.notify();
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |state, cx| {
                if state.generation != generation {
                    return;
                }
                state.content = match result {
                    Ok(Ok(content)) => content,
                    // Do not render raw transport errors, URLs or response bodies.
                    Ok(Err(error)) => Content::Error(match error.kind() {
                        "blocked" => "Сервис отказал в запросе. Попробуйте позднее.",
                        "auth" => "Запись недоступна в гостевом режиме.",
                        "parse" => "Сервис вернул данные в неожиданном формате.",
                        _ => "Не удалось получить данные. Проверьте соединение и повторите.",
                    }),
                    Err(_) => Content::Error("Не удалось завершить загрузку."),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// Load the selected feed and page with the current search string.
    fn load_feed(&mut self, cx: &mut Context<Self>) {
        let (api, feed, page, query) =
            (self.api.clone(), self.feed, self.page, self.search.clone());
        self.request(
            async move {
                catalog::load(&api, feed, page, &query)
                    .await
                    .map(Content::Feed)
            },
            cx,
        );
    }

    /// Open a specific title without opening its external link or player.
    fn load_title(&mut self, summary: AnimeSummary, cx: &mut Context<Self>) {
        let api = self.api.clone();
        self.request(
            async move {
                catalog::title(&api, &summary)
                    .await
                    .map(|title| Content::Title(Box::new(title)))
            },
            cx,
        );
    }

    /// Navigate to a feed and clear the previous query and page number.
    fn select_feed(&mut self, feed: Feed, cx: &mut Context<Self>) {
        self.feed = feed;
        self.page = 1;
        self.search.clear();
        self.load_feed(cx);
    }

    /// Handle single-line keyboard search without blocking UI or changing the global keyboard.
    fn handle_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if key.modifiers.control || key.modifiers.alt || key.modifiers.platform {
            return;
        }
        match key.key.as_str() {
            "enter" => {
                self.page = 1;
                self.load_feed(cx);
            }
            "backspace" => {
                self.search.pop();
                cx.notify();
            }
            "escape" => {
                self.select_feed(self.feed, cx);
            }
            _ => {
                if let Some(text) = key
                    .key_char
                    .as_deref()
                    .filter(|t| !t.chars().any(char::is_control))
                {
                    if self.search.len().saturating_add(text.len()) <= 240 {
                        self.search.push_str(text);
                        cx.notify();
                    }
                }
            }
        }
    }
}

impl Render for WindowState {
    /// Construct the scrollable catalog, loaded title, or request state with native GPUI elements.
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let search = if self.search.is_empty() {
            "Начните вводить название, Enter — поиск".to_owned()
        } else {
            self.search.clone()
        };
        let has_next = matches!(&self.content, Content::Feed(page) if page.has_next);
        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .px_6()
            .py_4()
            .child(img(LOGO_PATH).size(px(30.0)).flex_none())
            .child(
                div()
                    .text_xl()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(ACCENT))
                    .child("AniLib"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child("GPUI / EXPERIMENTAL"),
            )
            .child(div().flex_1())
            .child(
                button("releases", "Новинки")
                    .on_click(cx.listener(|this, _, _, cx| this.select_feed(Feed::Latest, cx))),
            )
            .child(
                button("catalog", "Каталог")
                    .on_click(cx.listener(|this, _, _, cx| this.select_feed(Feed::Catalog, cx))),
            );
        let search_box = div()
            .id("search")
            .mx_6()
            .mb_4()
            .p_3()
            .rounded_lg()
            .bg(rgb(PANEL))
            .text_color(rgb(if self.search.is_empty() { MUTED } else { TEXT }))
            .on_click(cx.listener(|this, _, window, _| window.focus(&this.focus)))
            .child(search);
        let mut body = div()
            .id("workspace")
            .flex_1()
            .min_h_0()
            .px_6()
            .overflow_y_scroll();
        match &self.content {
            Content::Loading => {
                body = body.child(message(
                    "Загрузка",
                    "Получаем данные через общий движок AniLib.",
                ))
            }
            Content::Error(error) => {
                body = body.child(message(error, "Enter повторяет запрос текущего списка."))
            }
            Content::Feed(page) if page.items.is_empty() => {
                body = body.child(message(
                    "Ничего не найдено",
                    "Измените название или откройте новинки.",
                ))
            }
            Content::Feed(page) => {
                body =
                    body.child(div().flex().flex_wrap().gap_3().pb_4().children(
                        page.items.iter().enumerate().map(|(index, summary)| {
                            let title = summary.clone();
                            let label = catalog::localized(summary).to_owned();
                            let original = summary.name.clone();
                            let year = summary.release_date_string.clone().unwrap_or_default();
                            div()
                                .id(("card", index))
                                .w(px(214.))
                                .min_h(px(110.))
                                .flex()
                                .flex_col()
                                .justify_between()
                                .gap_2()
                                .p_3()
                                .rounded_lg()
                                .bg(rgb(PANEL))
                                .border_1()
                                .border_color(rgb(0x292c44))
                                .cursor_pointer()
                                .hover(|x| x.bg(rgb(0x252844)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.load_title(title.clone(), cx)
                                }))
                                .child(div().text_sm().text_color(rgb(ACCENT)).child(year))
                                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(label))
                                .child(div().text_xs().text_color(rgb(MUTED)).child(original))
                        }),
                    ));
            }
            Content::Title(title) => {
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .p_4()
                        .rounded_lg()
                        .bg(rgb(PANEL))
                        .child(
                            button("back", "← К списку")
                                .on_click(cx.listener(|this, _, _, cx| this.load_feed(cx))),
                        )
                        .child(
                            div()
                                .text_2xl()
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(catalog::localized(&title.detail.base).to_owned()),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(MUTED))
                                .child(title.detail.description.clone()),
                        )
                        .child(
                            div()
                                .mt_3()
                                .font_weight(gpui::FontWeight::BOLD)
                                .child("Эпизоды"),
                        )
                        .children(match &title.episodes {
                            Ok(rows) if !rows.is_empty() => rows
                                .iter()
                                .map(|row| format!("Эпизод {}", row.number))
                                .collect::<Vec<_>>(),
                            Ok(_) => vec!["Нет доступных эпизодов.".into()],
                            Err(_) => vec!["Не удалось загрузить список эпизодов.".into()],
                        }),
                );
            }
        }
        let footer = div()
            .flex()
            .px_6()
            .py_3()
            .gap_4()
            .items_center()
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child("Гостевой режим · метаданные без воспроизведения"),
            )
            .child(div().flex_1())
            .when(matches!(self.content, Content::Feed(_)), |d| {
                d.when(self.page > 1, |d| {
                    d.child(
                        button("previous", "←").on_click(cx.listener(|this, _, _, cx| {
                            this.page = this.page.saturating_sub(1).max(1);
                            this.load_feed(cx);
                        })),
                    )
                })
                .child(format!("Стр. {}", self.page))
                .when(has_next, |d| {
                    d.child(button("next", "→").on_click(cx.listener(|this, _, _, cx| {
                        this.page = this.page.saturating_add(1);
                        this.load_feed(cx);
                    })))
                })
            });
        div()
            .size_full()
            .bg(rgb(BACKGROUND))
            .text_color(rgb(TEXT))
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::handle_key))
            .child(header)
            .child(search_box)
            .child(body)
            .child(footer)
    }
}

/// Visible action with pointer affordance.
fn button(id: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .rounded_md()
        .px_3()
        .py_2()
        .bg(rgb(PANEL))
        .text_color(rgb(TEXT))
        .text_sm()
        .cursor_pointer()
        .hover(|x| x.bg(rgb(0x292c44)))
        .child(label)
}

/// Shared message layout for loading, empty and failed requests.
fn message(title: &'static str, detail: &'static str) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .rounded_lg()
        .bg(rgb(PANEL))
        .p_5()
        .child(
            div()
                .text_lg()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(div().text_sm().text_color(rgb(MUTED)).child(detail))
}
